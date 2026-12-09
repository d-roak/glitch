//! Frame processing for one Hyperliquid WebSocket connection.
//!
//! The transport must give each socket its own session and discard its queued
//! frames on loss. Correlation is scoped to the socket, not to the account.
//! An info event carries wire data that still needs account-level validation
//! and reconciliation before use in an execution decision.

use std::{
    collections::{BTreeMap, VecDeque},
    fmt,
    marker::PhantomData,
    time::{Duration, Instant},
};

use glitch_num::{Dec, Instrument, Price, Qty};
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor, value::MapAccessDeserializer},
};
use serde_json::{Value, json, value::RawValue};

const INTERVAL: &str = "3m";
const INTERVAL_MS: u64 = 180_000;
const DAY_MS: u64 = 86_400_000;
const MAX_INFLIGHT: usize = 8;
const MAX_SENT_PER_MINUTE: usize = 100;
const MAX_SUBSCRIPTIONS: usize = 32;
const MAX_OUTBOUND_BYTES: usize = 8192;
const MAX_FRAME_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy)]
pub enum Info<'a> {
    ClearinghouseState,
    FrontendOpenOrders,
    OrderStatus(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionError {
    InvalidRequest,
    Limit,
    StaleMarket,
    TransportLost,
    Protocol,
}

impl fmt::Display for SessionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidRequest => "invalid WebSocket request",
            Self::Limit => "WebSocket session limit reached",
            Self::StaleMarket => "market update outside the allowed time window",
            Self::TransportLost => "WebSocket disconnected or info request expired",
            Self::Protocol => "invalid WebSocket frame or reply",
        })
    }
}

impl std::error::Error for SessionError {}

pub struct Candle {
    pub open_ms: u64,
    pub close_ms: u64,
    pub open: Price,
    pub high: Price,
    pub low: Price,
    pub close: Price,
    pub volume: Qty,
    pub trades: u64,
}

pub struct Level {
    pub price: Price,
    pub size: Qty,
}

pub struct Book {
    pub time_ms: u64,
    pub bids: Vec<Level>,
    pub asks: Vec<Level>,
}

pub enum Event {
    Control,
    Book(Book),
    /// Updates can include the current, still forming three-minute bar.
    Candles(Vec<Candle>),
    /// Correlated wire data. Account meaning, freshness and identity still
    /// require separate validation.
    Info {
        id: u64,
        data: Box<RawValue>,
    },
}

struct Pending {
    kind: &'static str,
    deadline: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Subscription {
    Book,
    Candle,
}

type SubscriptionKey = (Subscription, String);

pub struct Session {
    user: String,
    timeout: Duration,
    next_id: u64,
    pending: BTreeMap<u64, Pending>,
    terminal: Option<SessionError>,
    subscriptions: BTreeMap<SubscriptionKey, Option<Instant>>,
    sent: VecDeque<Instant>,
}

impl Session {
    /// Bind one socket to a public account address and response timeout.
    pub fn new(user: &str, timeout: Duration) -> Result<Self, SessionError> {
        if !hex_id(user, 40) || timeout.is_zero() {
            return Err(SessionError::InvalidRequest);
        }
        Ok(Self {
            user: user.to_owned(),
            timeout,
            next_id: 1,
            pending: BTreeMap::new(),
            terminal: None,
            subscriptions: BTreeMap::new(),
            sent: VecDeque::new(),
        })
    }

    /// The caller verifies the instrument exists and sends the returned text as-is.
    pub fn subscribe(
        &mut self,
        kind: Subscription,
        instrument: &Instrument,
        now: Instant,
    ) -> Result<String, SessionError> {
        self.check_deadlines(now)?;
        let coin = instrument.coin();
        let key = (kind, coin.to_owned());
        if self.subscriptions.contains_key(&key) {
            self.terminate(SessionError::InvalidRequest);
            return Err(SessionError::InvalidRequest);
        }
        if self.subscriptions.len() >= MAX_SUBSCRIPTIONS {
            return self.limit();
        }
        let deadline = self.response_deadline(now)?;
        let subscription = match kind {
            Subscription::Book => json!({"type":"l2Book","coin":coin}),
            Subscription::Candle => json!({"type":"candle","coin":coin,"interval":INTERVAL}),
        };
        let frame = self.send(
            json!({"method":"subscribe","subscription":subscription}),
            now,
        )?;
        self.subscriptions.insert(key, Some(deadline));
        Ok(frame)
    }

    /// The transport schedules heartbeats. Pings share the connection send budget.
    pub fn ping(&mut self, now: Instant) -> Result<String, SessionError> {
        self.check_deadlines(now)?;
        self.send(json!({"method":"ping"}), now)
    }

    /// The caller sends the returned text as-is and retires the session on send loss.
    pub fn post(&mut self, request: Info<'_>, now: Instant) -> Result<String, SessionError> {
        self.check_deadlines(now)?;
        let deadline = self.response_deadline(now)?;
        let (kind, payload) = match request {
            Info::ClearinghouseState => (
                "clearinghouseState",
                json!({"type":"clearinghouseState","user":self.user}),
            ),
            Info::FrontendOpenOrders => (
                "frontendOpenOrders",
                json!({"type":"frontendOpenOrders","user":self.user}),
            ),
            Info::OrderStatus(id) if hex_id(id, 32) => (
                "orderStatus",
                json!({"type":"orderStatus","user":self.user,"oid":id}),
            ),
            Info::OrderStatus(_) => return Err(SessionError::InvalidRequest),
        };
        let id = self.next_id;
        let next_id = id.checked_add(1).ok_or(SessionError::InvalidRequest)?;
        let frame = self.send(
            json!({"method":"post","id":id,"request":{"type":"info","payload":payload}}),
            now,
        )?;
        self.next_id = next_id;
        self.pending.insert(id, Pending { kind, deadline });
        Ok(frame)
    }

    fn response_deadline(&mut self, now: Instant) -> Result<Instant, SessionError> {
        if self.pending_count() >= MAX_INFLIGHT {
            return self.limit();
        }
        now.checked_add(self.timeout)
            .ok_or(SessionError::InvalidRequest)
    }

    fn send(&mut self, frame: Value, now: Instant) -> Result<String, SessionError> {
        let text = frame.to_string();
        while self
            .sent
            .front()
            .is_some_and(|sent| now.saturating_duration_since(*sent) >= Duration::from_secs(60))
        {
            self.sent.pop_front();
        }
        if text.len() > MAX_OUTBOUND_BYTES || self.sent.len() >= MAX_SENT_PER_MINUTE {
            return self.limit();
        }
        self.sent.push_back(now);
        Ok(text)
    }

    fn limit<T>(&mut self) -> Result<T, SessionError> {
        self.terminate(SessionError::Limit);
        Err(SessionError::Limit)
    }

    /// The driver also calls this on its timer, including during frame silence.
    pub fn check_deadlines(&mut self, now: Instant) -> Result<(), SessionError> {
        if self.pending.values().any(|request| now >= request.deadline)
            || self
                .subscriptions
                .values()
                .flatten()
                .any(|deadline| now >= *deadline)
        {
            self.transport_lost();
        }
        self.terminal.map_or(Ok(()), Err)
    }

    pub fn transport_lost(&mut self) {
        self.terminate(SessionError::TransportLost);
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len() + self.subscriptions.values().flatten().count()
    }

    /// Validate at receipt. Consumers must recheck freshness at decision time.
    /// Supply UTC Unix milliseconds and a monotonic time from the same receipt.
    pub fn receive(
        &mut self,
        text: &str,
        now: Instant,
        wall_ms: u64,
    ) -> Result<Event, SessionError> {
        self.check_deadlines(now)?;
        let result = self.decode(text, wall_ms);
        if matches!(result, Err(SessionError::Protocol)) {
            self.terminate(SessionError::Protocol);
        }
        result
    }

    fn terminate(&mut self, error: SessionError) {
        self.terminal.get_or_insert(error);
        self.pending.clear();
        self.subscriptions.clear();
    }

    fn decode(&mut self, text: &str, wall_ms: u64) -> Result<Event, SessionError> {
        use SessionError::Protocol;

        if text.len() > MAX_FRAME_BYTES {
            return Err(Protocol);
        }
        let Object(frame) = parse::<Object<Frame>>(text)?;
        let data = frame.data.map(RawValue::get);
        match frame.channel {
            Channel::Pong if data.is_none() => Ok(Event::Control),
            Channel::Pong => {
                let _: Object<Empty> = parse(data.ok_or(Protocol)?)?;
                Ok(Event::Control)
            }
            Channel::Book => {
                let Object(raw) = parse::<Object<RawBook>>(data.ok_or(Protocol)?)?;
                self.require_ack(Subscription::Book, &raw.coin)?;
                raw.validate(wall_ms).map(Event::Book)
            }
            Channel::Candle => {
                let data = data.ok_or(Protocol)?;
                let rows = if data.starts_with('[') {
                    parse::<Vec<Object<RawCandle>>>(data)?
                } else {
                    vec![parse(data)?]
                };
                if !(1..=5000).contains(&rows.len()) {
                    return Err(Protocol);
                }
                let coin = &rows.first().ok_or(Protocol)?.0.s;
                self.require_ack(Subscription::Candle, coin)?;
                let candles: Vec<_> = rows
                    .iter()
                    .map(|Object(row)| row.validate(coin))
                    .collect::<Result<_, _>>()?;
                if candles
                    .array_windows()
                    .any(|[first, second]| first.open_ms >= second.open_ms)
                {
                    return Err(Protocol);
                }
                let earliest = (wall_ms - wall_ms % DAY_MS).saturating_sub(DAY_MS);
                if candles.first().ok_or(Protocol)?.open_ms < earliest
                    || candles.last().ok_or(Protocol)?.open_ms > wall_ms
                {
                    return Err(SessionError::StaleMarket);
                }
                Ok(Event::Candles(candles))
            }
            Channel::Subscription => self.ack(parse::<Object<Ack>>(data.ok_or(Protocol)?)?.0),
            Channel::Post => self.correlate(parse::<Object<Post>>(data.ok_or(Protocol)?)?.0),
        }
    }

    fn require_ack(&self, kind: Subscription, coin: &str) -> Result<(), SessionError> {
        match self.subscriptions.get(&(kind, coin.to_owned())) {
            Some(None) => Ok(()),
            _ => Err(SessionError::Protocol),
        }
    }

    fn ack(&mut self, ack: Ack) -> Result<Event, SessionError> {
        let key = match ack.subscription.0 {
            RawSubscription::Book {
                coin,
                n_sig_figs: None,
                mantissa: None,
                fast: false,
            } => (Subscription::Book, coin),
            RawSubscription::Candle { coin, interval } if interval == INTERVAL => {
                (Subscription::Candle, coin)
            }
            _ => return Err(SessionError::Protocol),
        };
        let deadline = self
            .subscriptions
            .get_mut(&key)
            .ok_or(SessionError::Protocol)?;
        deadline.take().ok_or(SessionError::Protocol)?;
        Ok(Event::Control)
    }

    fn correlate(&mut self, post: Post) -> Result<Event, SessionError> {
        use SessionError::Protocol;

        let pending = self.pending.remove(&post.id).ok_or(Protocol)?;
        let info = post.response.0.payload.0;
        if pending.kind != info.kind {
            return Err(Protocol);
        }
        let expected_start = if pending.kind == "frontendOpenOrders" {
            '['
        } else {
            '{'
        };
        let valid_shape = info.data.get().starts_with(expected_start);
        if !valid_shape {
            return Err(Protocol);
        }
        validate_info_json(info.data.get(), 0)?;
        Ok(Event::Info {
            id: post.id,
            data: info.data,
        })
    }
}

// Account schemas belong to the account validator. Check JSON keys and
// numeric syntax here while preserving the original payload for that validator.
fn validate_info_json(text: &str, depth: u8) -> Result<(), SessionError> {
    use SessionError::Protocol;

    if depth >= 64 {
        return Err(Protocol);
    }
    match text.as_bytes().first() {
        Some(b'{') => {
            let RawObject(fields) = parse(text)?;
            for value in fields.into_values() {
                validate_info_json(value.get(), depth + 1)?;
            }
        }
        Some(b'[') => {
            for value in parse::<Vec<&RawValue>>(text)? {
                validate_info_json(value.get(), depth + 1)?;
            }
        }
        Some(b'-' | b'0'..=b'9') => {
            Dec::parse(text).map_err(|_| Protocol)?;
        }
        _ => {}
    }
    Ok(())
}

// Serde's derived struct decoder also accepts positional arrays. Wire
// records must be JSON objects even when all array elements have valid types.
struct Object<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectVisitor<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectVisitor<T> {
            type Value = Object<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Object)
            }
        }

        deserializer.deserialize_map(ObjectVisitor(PhantomData))
    }
}

struct RawObject<'a>(BTreeMap<String, &'a RawValue>);

impl<'de> Deserialize<'de> for RawObject<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectVisitor;

        impl<'de> Visitor<'de> for ObjectVisitor {
            type Value = RawObject<'de>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("JSON object with unique keys")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut fields = BTreeMap::new();
                while let Some((key, value)) = map.next_entry()? {
                    if fields.insert(key, value).is_some() {
                        return Err(serde::de::Error::custom("duplicate JSON key"));
                    }
                }
                Ok(RawObject(fields))
            }
        }

        deserializer.deserialize_map(ObjectVisitor)
    }
}

fn hex_id(id: &str, digits: usize) -> bool {
    id.strip_prefix("0x")
        .is_some_and(|hex| hex.len() == digits && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn check_time(timestamp: u64, now: u64, max_age: u64) -> Result<(), SessionError> {
    if now.checked_sub(timestamp).is_none_or(|age| age > max_age) {
        return Err(SessionError::StaleMarket);
    }
    Ok(())
}

fn parse<'de, T: Deserialize<'de>>(text: &'de str) -> Result<T, SessionError> {
    serde_json::from_str(text).map_err(|_| SessionError::Protocol)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame<'a> {
    channel: Channel,
    #[serde(borrow, default)]
    data: Option<&'a RawValue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Channel {
    #[serde(rename = "subscriptionResponse")]
    Subscription,
    Post,
    Candle,
    #[serde(rename = "l2Book")]
    Book,
    Pong,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ack {
    #[serde(rename = "method")]
    _method: SubscribeMethod,
    subscription: Object<RawSubscription>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum SubscribeMethod {
    Subscribe,
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
enum RawSubscription {
    #[serde(rename = "l2Book")]
    Book {
        coin: String,
        #[serde(rename = "nSigFigs")]
        n_sig_figs: Option<u8>,
        mantissa: Option<u8>,
        #[serde(default)]
        fast: bool,
    },
    #[serde(rename = "candle")]
    Candle { coin: String, interval: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Post {
    id: u64,
    response: Object<Response>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    #[serde(rename = "type")]
    _kind: ResponseKind,
    payload: Object<InfoPayload>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum ResponseKind {
    Info,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InfoPayload {
    #[serde(rename = "type")]
    kind: String,
    data: Box<RawValue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBook {
    coin: String,
    time: u64,
    levels: [Vec<Object<RawLevel>>; 2],
    #[serde(default)]
    fast: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLevel {
    px: String,
    sz: String,
    n: u64,
}

impl RawBook {
    fn validate(self, wall_ms: u64) -> Result<Book, SessionError> {
        use SessionError::Protocol;

        let [bids, asks] = self.levels;
        let max_levels = if self.fast { 5 } else { 20 };
        let bids = levels(bids, max_levels)?;
        let asks = levels(asks, max_levels)?;
        let (bid, ask) = (bids.first().ok_or(Protocol)?, asks.first().ok_or(Protocol)?);
        if !bid.price.as_dec().compare(ask.price.as_dec()).is_lt()
            || bids
                .array_windows()
                .any(|[first, second]| !first.price.as_dec().compare(second.price.as_dec()).is_gt())
            || asks
                .array_windows()
                .any(|[first, second]| !first.price.as_dec().compare(second.price.as_dec()).is_lt())
        {
            return Err(Protocol);
        }
        check_time(self.time, wall_ms, 5_000)?;
        Ok(Book {
            time_ms: self.time,
            bids,
            asks,
        })
    }
}

fn levels(rows: Vec<Object<RawLevel>>, max: usize) -> Result<Vec<Level>, SessionError> {
    if !(1..=max).contains(&rows.len()) {
        return Err(SessionError::Protocol);
    }
    rows.into_iter()
        .map(|Object(row)| {
            if row.n == 0 {
                return Err(SessionError::Protocol);
            }
            Ok(Level {
                price: price(&row.px)?,
                size: Dec::parse(&row.sz)
                    .and_then(Qty::new)
                    .map_err(|_| SessionError::Protocol)?,
            })
        })
        .collect()
}

fn price(value: &str) -> Result<Price, SessionError> {
    Dec::parse(value)
        .and_then(Price::new)
        .map_err(|_| SessionError::Protocol)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCandle {
    s: String,
    i: String,
    t: u64,
    #[serde(rename = "T")]
    end: u64,
    o: String,
    h: String,
    l: String,
    c: String,
    v: String,
    n: u64,
}

impl RawCandle {
    fn validate(&self, coin: &str) -> Result<Candle, SessionError> {
        use SessionError::Protocol;

        let (open, high, low, close) = (
            price(&self.o)?,
            price(&self.h)?,
            price(&self.l)?,
            price(&self.c)?,
        );
        let volume = Dec::parse(&self.v)
            .and_then(Qty::new)
            .map_err(|_| Protocol)?;
        if self.s != coin
            || self.i != INTERVAL
            || self.n == 0
            || !self.t.is_multiple_of(INTERVAL_MS)
            || self.t.checked_add(INTERVAL_MS - 1) != Some(self.end)
            || [open, close].iter().any(|price| {
                price.as_dec().compare(low.as_dec()).is_lt()
                    || price.as_dec().compare(high.as_dec()).is_gt()
            })
        {
            return Err(Protocol);
        }
        Ok(Candle {
            open_ms: self.t,
            close_ms: self.end,
            open,
            high,
            low,
            close,
            volume,
            trades: self.n,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(
        clippy::unwrap_used,
        reason = "fixed session and generated frame fixtures"
    )]
    fn serialized_outbound_byte_limit_is_inclusive() {
        let now = Instant::now();
        let mut session = Session::new(
            "0x0000000000000000000000000000000000000001",
            Duration::from_secs(2),
        )
        .unwrap();
        for bytes in [MAX_OUTBOUND_BYTES, MAX_OUTBOUND_BYTES + 1] {
            // Four UTF-8 bytes per symbol, plus a pair of enclosing quotes.
            let frame = json!(format!(
                "{}{}",
                "🦊".repeat((bytes - 2) / 4),
                "x".repeat((bytes - 2) % 4)
            ));
            let result = session.send(frame, now);
            if bytes == MAX_OUTBOUND_BYTES {
                assert_eq!(result.unwrap().len(), bytes);
            } else {
                assert_eq!(result, Err(SessionError::Limit));
            }
        }
    }
}
