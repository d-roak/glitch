//! Frame processing for one Hyperliquid WebSocket connection.
//!
//! The transport must give each socket its own session and discard its queued
//! frames on loss. Correlation is scoped to the socket, not to the account.
//! An info event carries wire data that still needs account-level validation
//! and reconciliation before use in an execution decision.

use std::{
    collections::BTreeMap,
    fmt,
    time::{Duration, Instant},
};

use glitch_num::{Dec, Instrument, Money, Price, Qty};
use serde::Deserialize;
use serde_json::{Value, json};

const INTERVAL_MS: u64 = 60_000;
const MAX_PENDING: usize = 100;
const MAX_FRAME_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy)]
pub enum Info<'a> {
    ClearinghouseState,
    OpenOrders,
    OrderStatus(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionError {
    InvalidRequest,
    StaleMarket,
    TransportLost,
    Protocol,
}

impl fmt::Display for SessionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidRequest => "invalid WebSocket request or request limit reached",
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
    pub volume: Money,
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
    /// Updates can include the current, still forming minute.
    Candles(Vec<Candle>),
    /// Correlated wire data. Account meaning, freshness and identity still
    /// require separate validation.
    Info {
        id: u64,
        data: Value,
    },
}

struct Pending {
    kind: &'static str,
    deadline: Instant,
}

pub struct Session {
    instrument: Instrument,
    user: String,
    timeout: Duration,
    next_id: u64,
    pending: BTreeMap<u64, Pending>,
    terminal: Option<SessionError>,
}

impl Session {
    /// Bind one socket to a native perpetual and a public account address.
    /// The caller must establish market existence and choose an info timeout.
    pub fn new(
        instrument: Instrument,
        user: &str,
        timeout: Duration,
    ) -> Result<Self, SessionError> {
        if !hex_id(user, 40) || timeout.is_zero() {
            return Err(SessionError::InvalidRequest);
        }
        Ok(Self {
            instrument,
            user: user.to_owned(),
            timeout,
            next_id: 1,
            pending: BTreeMap::new(),
            terminal: None,
        })
    }

    pub fn subscriptions(&self) -> [Value; 2] {
        let coin = self.instrument.coin();
        [
            json!({"method":"subscribe","subscription":{"type":"l2Book","coin":coin}}),
            json!({"method":"subscribe","subscription":{"type":"candle","coin":coin,"interval":"1m"}}),
        ]
    }

    pub fn post(&mut self, request: Info<'_>, now: Instant) -> Result<Value, SessionError> {
        self.check_deadlines(now)?;
        if self.pending.len() >= MAX_PENDING {
            return Err(SessionError::InvalidRequest);
        }
        let (kind, payload) = match request {
            Info::ClearinghouseState => (
                "clearinghouseState",
                json!({"type":"clearinghouseState","user":self.user}),
            ),
            Info::OpenOrders => ("openOrders", json!({"type":"openOrders","user":self.user})),
            Info::OrderStatus(id) if hex_id(id, 32) => (
                "orderStatus",
                json!({"type":"orderStatus","user":self.user,"oid":id}),
            ),
            Info::OrderStatus(_) => return Err(SessionError::InvalidRequest),
        };
        let deadline = now
            .checked_add(self.timeout)
            .ok_or(SessionError::InvalidRequest)?;
        let id = self.next_id;
        self.next_id = id.checked_add(1).ok_or(SessionError::InvalidRequest)?;
        self.pending.insert(id, Pending { kind, deadline });
        Ok(json!({"method":"post","id":id,"request":{"type":"info","payload":payload}}))
    }

    /// The driver also calls this on its timer, including during frame silence.
    pub fn check_deadlines(&mut self, now: Instant) -> Result<(), SessionError> {
        if self.pending.values().any(|request| now >= request.deadline) {
            self.transport_lost();
        }
        self.terminal.map_or(Ok(()), Err)
    }

    pub fn transport_lost(&mut self) {
        self.terminate(SessionError::TransportLost);
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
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
    }

    fn decode(&mut self, text: &str, wall_ms: u64) -> Result<Event, SessionError> {
        use SessionError::Protocol;

        if text.len() > MAX_FRAME_BYTES {
            return Err(Protocol);
        }
        let frame: Frame = serde_json::from_str(text).map_err(|_| Protocol)?;
        let coin = self.instrument.coin();
        match frame {
            Frame::Book(raw) => raw.validate(coin, wall_ms).map(Event::Book),
            Frame::Candle(raw) => {
                let rows = match raw {
                    CandleUpdates::One(row) => vec![row],
                    CandleUpdates::Many(rows) => rows,
                };
                let candles: Vec<_> = rows
                    .into_iter()
                    .map(|row| row.validate(coin))
                    .collect::<Result<_, _>>()?;
                let newest = candles.last().ok_or(Protocol)?;
                if candles
                    .array_windows()
                    .any(|[first, second]| first.open_ms >= second.open_ms)
                {
                    return Err(Protocol);
                }
                check_time(newest.open_ms, wall_ms, INTERVAL_MS * 2 - 1)?;
                Ok(Event::Candles(candles))
            }
            Frame::Subscription(ack) if self.subscriptions().contains(&ack) => Ok(Event::Control),
            Frame::Post(post) => self.correlate(post),
            Frame::Subscription(_) => Err(Protocol),
        }
    }

    fn correlate(&mut self, post: Post) -> Result<Event, SessionError> {
        use SessionError::Protocol;

        let pending = self.pending.remove(&post.id).ok_or(Protocol)?;
        let Response::Info(info) = post.response;
        if pending.kind != info.kind {
            return Err(Protocol);
        }
        let valid_shape = match pending.kind {
            "openOrders" => info.data.is_array(),
            _ => info.data.is_object(),
        };
        if !valid_shape {
            return Err(Protocol);
        }
        Ok(Event::Info {
            id: post.id,
            data: info.data,
        })
    }
}

fn hex_id(id: &str, digits: usize) -> bool {
    id.strip_prefix("0x")
        .is_some_and(|hex| hex.len() == digits && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn check_time(timestamp: u64, now: u64, max_age: u64) -> Result<(), SessionError> {
    if timestamp == 0 || now.checked_sub(timestamp).is_none_or(|age| age > max_age) {
        return Err(SessionError::StaleMarket);
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(tag = "channel", content = "data")]
enum Frame {
    #[serde(rename = "subscriptionResponse")]
    Subscription(Value),
    #[serde(rename = "post")]
    Post(Post),
    #[serde(rename = "candle")]
    Candle(CandleUpdates),
    #[serde(rename = "l2Book")]
    Book(RawBook),
}

#[derive(Deserialize)]
struct Post {
    id: u64,
    response: Response,
}

#[derive(Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase")]
enum Response {
    Info(InfoPayload),
}

#[derive(Deserialize)]
struct InfoPayload {
    #[serde(rename = "type")]
    kind: String,
    data: Value,
}

#[derive(Deserialize)]
struct RawBook {
    coin: String,
    time: u64,
    levels: [Vec<RawLevel>; 2],
}

#[derive(Deserialize)]
struct RawLevel {
    px: String,
    sz: String,
    n: u64,
}

impl RawBook {
    fn validate(self, coin: &str, wall_ms: u64) -> Result<Book, SessionError> {
        use SessionError::Protocol;

        let [bids, asks] = self.levels;
        let bids = levels(bids)?;
        let asks = levels(asks)?;
        let (bid, ask) = (bids.first().ok_or(Protocol)?, asks.first().ok_or(Protocol)?);
        if self.coin != coin
            || !bid.price.as_dec().compare(ask.price.as_dec()).is_lt()
            || bids
                .array_windows()
                .any(|[first, second]| !first.price.as_dec().compare(second.price.as_dec()).is_gt())
            || asks
                .array_windows()
                .any(|[first, second]| !first.price.as_dec().compare(second.price.as_dec()).is_lt())
        {
            return Err(Protocol);
        }
        check_time(self.time, wall_ms, 2_000)?;
        Ok(Book {
            time_ms: self.time,
            bids,
            asks,
        })
    }
}

fn levels(rows: Vec<RawLevel>) -> Result<Vec<Level>, SessionError> {
    rows.into_iter()
        .map(|row| {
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
#[serde(untagged)]
enum CandleUpdates {
    One(RawCandle),
    Many(Vec<RawCandle>),
}

#[derive(Deserialize)]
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
}

impl RawCandle {
    fn validate(self, coin: &str) -> Result<Candle, SessionError> {
        use SessionError::Protocol;

        let (open, high, low, close) = (
            price(&self.o)?,
            price(&self.h)?,
            price(&self.l)?,
            price(&self.c)?,
        );
        let volume = Dec::parse(&self.v)
            .and_then(Money::new)
            .map_err(|_| Protocol)?;
        if self.s != coin
            || self.i != "1m"
            || !self.t.is_multiple_of(INTERVAL_MS)
            || self.t.checked_add(INTERVAL_MS - 1) != Some(self.end)
            || volume
                .as_dec()
                .compare(&Dec::parse("0").map_err(|_| Protocol)?)
                .is_lt()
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
        })
    }
}
