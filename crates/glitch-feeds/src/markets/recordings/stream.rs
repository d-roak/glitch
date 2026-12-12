//! Public venue WebSocket streams recorded into the rolling market archive.
//!
//! `serve` runs one stream per enabled venue and instrument until the process exits.
//! The `recordings-record-bitget` command runs one bounded Bitget stream.

use std::{
    collections::BTreeMap,
    future::Future,
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, SystemTime},
};

use futures_util::{SinkExt, StreamExt};
use glitch_collect::binance::{
    USD_M_SYMBOLS,
    depth::{Depth, Market},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, value::RawValue};
use tokio::{
    net::TcpStream,
    time::{Instant, MissedTickBehavior, interval, sleep, timeout},
};
use tokio_websockets::{
    ClientBuilder, Error, Limits, MaybeTlsStream, Message, WebSocketStream, upgrade,
};

use super::{
    ARCHIVE, GapReason, MAX_BATCH, Record, Sources, append,
    binance::Segment,
    bitget::{self, MAX_FRAME, Receipt, write_gap, write_line},
    coinbase, hyperliquid,
};
use crate::http::now_ms;

const ATTEMPTS: u32 = 8;
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const SNAPSHOT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_SNAPSHOT: usize = 1024 * 1024;
const HEARTBEAT: Duration = Duration::from_secs(30);
const STALE: Duration = Duration::from_secs(45);
/// Books are stored at most this often per stream. Each book record is a complete
/// top-of-book snapshot, so dropping the ones in between loses no state. Busy venues
/// send 15+ a second, which filled the per-stream byte cap in minutes and left no
/// room for the trades that candles are built from.
const BOOK_SAMPLE_MS: i64 = 1000;
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

// ponytail: one lock serializes every stream's SQLite append; split the archive per
// stream if write contention shows up in flush latency.
static APPEND: Mutex<()> = Mutex::new(());

#[derive(Clone, Default, Serialize)]
pub(crate) struct Health {
    state: &'static str,
    blocked_reason: Option<&'static str>,
    last_message_ms: Option<i64>,
    latency_ms: Option<i64>,
    reconnect_count: u32,
    gap_count: u32,
    records: usize,
    books: usize,
}

impl Health {
    pub(crate) fn completed(&self) -> bool {
        self.state == "stopped" && self.books > 0
    }
}

#[derive(Serialize)]
pub(super) struct StreamHealth {
    instrument: String,
    #[serde(flatten)]
    health: Health,
}

/// Latest health of each running stream, shared between stream threads and the API.
#[derive(Clone, Default)]
pub(crate) struct Registry(Arc<Mutex<BTreeMap<(String, String), Health>>>);

impl Registry {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<(String, String), Health>> {
        // Entries are replaced whole, so a writer that panicked left the last complete value.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, venue: &str, instrument: &str, health: Health) {
        let _previous = self
            .lock()
            .insert((venue.into(), instrument.into()), health);
    }

    pub(super) fn snapshot(&self, venue: &str) -> Vec<StreamHealth> {
        self.lock()
            .iter()
            .filter(|((name, _), _)| name == venue)
            .map(|((_, instrument), health)| StreamHealth {
                instrument: instrument.clone(),
                health: health.clone(),
            })
            .collect()
    }
}

pub(super) struct Summary {
    pub(super) state: &'static str,
    pub(super) blocked_reason: Option<&'static str>,
    pub(super) last_message_ms: Option<i64>,
    pub(super) latency_ms: Option<i64>,
    pub(super) reconnect_count: u32,
    pub(super) gap_count: u32,
}

/// Venue state: `disabled`, `blocked` if any stream is, `live` when every stream is,
/// `degraded` when only some are, otherwise `connecting`.
pub(super) fn summarize(active: bool, streams: &[StreamHealth]) -> Summary {
    let health = streams.iter().map(|stream| &stream.health);
    let blocked = health.clone().find(|health| health.state == "blocked");
    let live = health
        .clone()
        .filter(|health| health.state == "live")
        .count();
    Summary {
        state: match () {
            () if !active => "disabled",
            () if blocked.is_some() => "blocked",
            () if live > 0 && live == streams.len() => "live",
            () if live > 0 => "degraded",
            () => "connecting",
        },
        blocked_reason: blocked.and_then(|health| health.blocked_reason),
        last_message_ms: health
            .clone()
            .filter_map(|health| health.last_message_ms)
            .max(),
        latency_ms: health.clone().filter_map(|health| health.latency_ms).max(),
        reconnect_count: health.clone().map(|health| health.reconnect_count).sum(),
        gap_count: health.map(|health| health.gap_count).sum(),
    }
}

/// Why a session ended. `Blocked` is terminal for the stream.
enum Stop {
    Gap(GapReason),
    Blocked(&'static str),
}

impl From<GapReason> for Stop {
    fn from(reason: GapReason) -> Self {
        Self::Gap(reason)
    }
}

/// Venue wire protocol state for one connection. A new connection starts fresh.
enum Protocol<'a> {
    Hyperliquid,
    Coinbase(coinbase::State),
    Bitget(bitget::Session<'a>),
    Binance {
        market: Market,
        depth: Box<Depth>,
        segment: Segment,
    },
}

#[derive(Deserialize)]
struct Combined<'a> {
    stream: &'a str,
    #[serde(borrow)]
    data: &'a RawValue,
}

struct Capture<'a> {
    root: &'a Path,
    sources: &'a Sources,
    venue: &'a str,
    instrument: &'a str,
    endpoint: String,
    subscriptions: Vec<String>,
    ping: Option<&'static str>,
    max_frame: usize,
    snapshot_url: Option<String>,
    http: reqwest::Client,
    batch: Vec<u8>,
    health: Health,
}

impl<'a> Capture<'a> {
    fn new(
        root: &'a Path,
        sources: &'a Sources,
        venue: &'a str,
        instrument: &'a str,
    ) -> crate::Result<Self> {
        if !sources.supports(venue, instrument) {
            return Err("unknown live venue or instrument".into());
        }
        let lower = instrument.to_ascii_lowercase();
        let usd_m = USD_M_SYMBOLS.contains(&instrument);
        let (endpoint, subscriptions, ping, snapshot_url) = match venue {
            "hyperliquid" => (
                "wss://api.hyperliquid.xyz/ws".into(),
                ["l2Book", "trades", "activeAssetCtx"]
                    .map(|kind| {
                        json!({"method": "subscribe", "subscription": {"type": kind, "coin": instrument}})
                            .to_string()
                    })
                    .into(),
                Some(r#"{"method":"ping"}"#),
                None,
            ),
            "coinbase" => (
                "wss://ws-feed.exchange.coinbase.com".into(),
                vec![
                    json!({"type": "subscribe", "product_ids": [instrument], "channels": ["level2_batch", "matches"]})
                        .to_string(),
                ],
                None,
                None,
            ),
            "bitget" => {
                let session = bitget::session(instrument, 0);
                let args = ["books", "publicTrade"].map(|topic| {
                    json!({"instType": session.product, "topic": topic, "symbol": session.symbol})
                });
                (
                    "wss://ws.bitget.com/v3/ws/public".into(),
                    vec![json!({"op": "subscribe", "args": args}).to_string()],
                    Some("ping"),
                    None,
                )
            }
            "binance" if usd_m => (
                format!("wss://fstream.binance.com/stream?streams={lower}@depth@100ms/{lower}@aggTrade"),
                Vec::new(),
                None,
                Some(format!("https://fapi.binance.com/fapi/v1/depth?symbol={instrument}&limit=1000")),
            ),
            "binance" => (
                format!("wss://stream.binance.com:9443/stream?streams={lower}@depth@100ms/{lower}@trade"),
                Vec::new(),
                None,
                Some(format!("https://api.binance.com/api/v3/depth?symbol={instrument}&limit=5000")),
            ),
            _ => return Err("live venue has no stream adapter".into()),
        };
        Ok(Self {
            root,
            sources,
            venue,
            instrument,
            endpoint,
            subscriptions,
            ping,
            // Coinbase sends the full order book, over 1 MB for BTC-USD, in one snapshot frame.
            max_frame: if venue == "coinbase" {
                coinbase::MAX_FRAME_BYTES
            } else {
                MAX_FRAME as usize
            },
            snapshot_url,
            http: reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .timeout(SNAPSHOT_TIMEOUT)
                .build()?,
            batch: Vec::new(),
            health: Health::default(),
        })
    }

    fn protocol(&self) -> crate::Result<Protocol<'a>> {
        let depth = self.sources.recording.depth;
        Ok(match self.venue {
            "hyperliquid" => Protocol::Hyperliquid,
            "coinbase" => Protocol::Coinbase(coinbase::State::default()),
            "bitget" => Protocol::Bitget(bitget::session(self.instrument, depth)),
            "binance" => {
                let market = if USD_M_SYMBOLS.contains(&self.instrument) {
                    Market::UsdM
                } else {
                    Market::Spot
                };
                Protocol::Binance {
                    market,
                    depth: Box::new(
                        Depth::new(market, self.instrument, depth)
                            .map_err(|_| "invalid Binance depth stream")?,
                    ),
                    segment: Segment::default(),
                }
            }
            _ => return Err("live venue has no stream adapter".into()),
        })
    }

    fn publish(&self) {
        self.sources
            .streams
            .set(self.venue, self.instrument, self.health.clone());
    }

    fn set_state(&mut self, state: &'static str) {
        self.health.state = state;
        self.publish();
    }

    fn blocked(mut self, reason: &'static str) -> Health {
        self.health.blocked_reason = Some(reason);
        self.set_state("blocked");
        self.health
    }

    fn flush(&mut self, time: i64) -> crate::Result<()> {
        if !self.batch.is_empty() {
            let _serial = APPEND
                .lock()
                .map_err(|_| "recording append lock poisoned")?;
            append(
                self.root,
                self.sources,
                self.venue,
                self.instrument,
                time,
                self.batch.as_slice(),
            )?;
            self.batch.clear();
        }
        Ok(())
    }

    fn gap(&mut self, reason: GapReason) -> crate::Result<()> {
        let time = now_ms()?;
        self.flush(time)?;
        write_gap(&mut self.batch, time, reason)?;
        self.flush(time)?;
        self.health.gap_count += 1;
        self.publish();
        Ok(())
    }

    async fn decode(
        &self,
        protocol: &mut Protocol<'_>,
        received_ms: i64,
        raw: &str,
    ) -> Result<Vec<Record>, Stop> {
        let depth = self.sources.recording.depth;
        let record = |(venue_ms, event)| Record {
            received_ms,
            venue_ms,
            event,
        };
        match protocol {
            Protocol::Hyperliquid => hyperliquid::decode(raw, self.instrument, received_ms, depth)
                .map_err(|error| self.reject(GapReason::Malformed, &error)),
            Protocol::Coinbase(state) => Ok(state
                .frame(self.instrument, depth, received_ms, raw)?
                .map(record)
                .into_iter()
                .collect()),
            Protocol::Bitget(session) => {
                let frame = serde_json::from_str(raw).map_err(|_| GapReason::Malformed)?;
                let mut reason = GapReason::Malformed;
                session
                    .decode(&Receipt { received_ms, frame }, &mut reason)
                    .map_err(|error| self.reject(reason, &error))
            }
            Protocol::Binance {
                market,
                depth,
                segment,
            } => {
                let message: Combined<'_> =
                    serde_json::from_str(raw).map_err(|_| GapReason::Malformed)?;
                let payload = message.data.get();
                let update = if message.stream.ends_with("@trade")
                    || message.stream.ends_with("@aggTrade")
                {
                    segment.trade(*market, self.instrument, payload)?
                } else {
                    if !depth.ready() {
                        segment.snapshot = Some(self.snapshot().await?);
                    }
                    let receipt = u64::try_from(received_ms).map_err(|_| GapReason::Malformed)?;
                    segment.depth(depth, receipt, payload)?
                };
                Ok(update
                    .map(|(venue_ms, event)| record((Some(venue_ms), event)))
                    .into_iter()
                    .collect())
            }
        }
    }

    /// Logs why a frame ended the session: the venue, stream and decoder message,
    /// never the payload.
    fn reject(&self, reason: GapReason, error: &dyn std::fmt::Display) -> Stop {
        eprintln!("live {}/{}: {error}", self.venue, self.instrument);
        reason.into()
    }

    /// Binance diff-depth needs a REST snapshot taken after the first buffered diff.
    async fn snapshot(&self) -> Result<String, Stop> {
        let url = self.snapshot_url.as_deref().ok_or(GapReason::Sequence)?;
        let response = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|_| GapReason::Disconnect)?;
        match response.status().as_u16() {
            200 => {}
            418 => return Err(Stop::Blocked("http_418")),
            429 => return Err(Stop::Blocked("http_429")),
            451 => return Err(Stop::Blocked("http_451")),
            _ => return Err(GapReason::Disconnect.into()),
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_SNAPSHOT as u64)
        {
            return Err(GapReason::Overflow.into());
        }
        let body = response.text().await.map_err(|_| GapReason::Disconnect)?;
        if body.len() > MAX_SNAPSHOT {
            return Err(GapReason::Overflow.into());
        }
        Ok(body)
    }

    async fn session(&mut self, socket: &mut Socket) -> crate::Result<Stop> {
        let mut protocol = self.protocol()?;
        for subscription in self.subscriptions.clone() {
            if !send(socket, Message::text(subscription)).await {
                return Ok(GapReason::Disconnect.into());
            }
        }
        let mut ticks = interval(Duration::from_secs(1));
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut last_book = Instant::now();
        let mut next_ping = last_book + HEARTBEAT;
        let mut pong_due = None;
        let mut venue_times = BTreeMap::new();
        let mut book_written_ms: Option<i64> = None;
        loop {
            let frame = tokio::select! {
                biased;
                _ = ticks.tick() => {
                    let now = Instant::now();
                    self.flush(now_ms()?)?;
                    self.publish();
                    if now.duration_since(last_book) >= STALE
                        || pong_due.is_some_and(|deadline| now >= deadline)
                    {
                        return Ok(GapReason::Stale.into());
                    }
                    if let Some(ping) = self.ping.filter(|_| now >= next_ping) {
                        if !send(socket, Message::text(ping)).await {
                            return Ok(GapReason::Disconnect.into());
                        }
                        pong_due = Some(Instant::now() + IO_TIMEOUT);
                        next_ping = now + HEARTBEAT;
                    }
                    continue;
                }
                frame = socket.next() => frame,
            };
            let received_ms = now_ms()?;
            let frame = match frame {
                Some(Ok(frame)) if !frame.is_close() => frame,
                Some(Err(Error::PayloadTooLong { .. })) => return Ok(GapReason::Overflow.into()),
                Some(Err(Error::Protocol(_))) => return Ok(GapReason::Malformed.into()),
                _ => return Ok(GapReason::Disconnect.into()),
            };
            // Any frame proves the connection is alive.
            pong_due = None;
            if frame.is_ping() {
                // The WebSocket transport queues the protocol pong on read.
                if !matches!(timeout(IO_TIMEOUT, socket.flush()).await, Ok(Ok(()))) {
                    return Ok(GapReason::Disconnect.into());
                }
                continue;
            }
            if frame.is_pong() {
                continue;
            }
            let Some(raw) = frame.as_text() else {
                return Ok(GapReason::Malformed.into());
            };
            if raw == "pong" {
                continue;
            }
            let records = match self.decode(&mut protocol, received_ms, raw).await {
                Ok(records) => records,
                Err(stop) => return Ok(stop),
            };
            let mut normalized = Vec::new();
            for record in &records {
                if record.kind() == "book" {
                    last_book = Instant::now();
                }
                // Venue clocks only move forward within one kind; context has no venue time.
                if let Some(time) = record.venue_ms {
                    let prior = venue_times.entry(record.kind()).or_insert(time);
                    if time < *prior {
                        return Ok(self.reject(
                            GapReason::Malformed,
                            &format!(
                                "{} venue clock moved back {} ms",
                                record.kind(),
                                *prior - time
                            ),
                        ));
                    }
                    *prior = time;
                }
                if let Err(error) = record.view(self.sources.recording.depth) {
                    return Ok(self.reject(GapReason::Malformed, &error));
                }
                if record.kind() == "book" {
                    if book_written_ms.is_some_and(|at| received_ms - at < BOOK_SAMPLE_MS) {
                        continue;
                    }
                    book_written_ms = Some(received_ms);
                }
                write_line(&mut normalized, record)?;
            }
            if normalized.len() as u64 > MAX_BATCH {
                return Ok(GapReason::Overflow.into());
            }
            if (self.batch.len() + normalized.len()) as u64 > MAX_BATCH {
                self.flush(received_ms)?;
            }
            if let Some(record) = records.last() {
                self.health.last_message_ms = Some(received_ms);
                self.health.latency_ms = record.venue_ms.map(|venue| received_ms - venue);
                if self.health.state != "live" {
                    self.set_state("live");
                }
            }
            self.batch.extend(normalized);
            self.health.records += records.len();
            self.health.books += records
                .iter()
                .filter(|record| record.kind() == "book")
                .count();
        }
    }

    /// Connects and reconnects until `stop` resolves, a terminal HTTP status, or
    /// `attempts` consecutive unproductive connections. `None` retries forever.
    async fn run(
        mut self,
        client: ClientBuilder<'_>,
        stop: impl Future<Output = ()>,
        attempts: Option<u32>,
    ) -> crate::Result<Health> {
        tokio::pin!(stop);
        self.set_state("connecting");
        self.gap(GapReason::CaptureBoundary)?;
        let mut failures = 0_u32;
        let mut connected = false;
        loop {
            let connection = tokio::select! {
                biased;
                () = &mut stop => break,
                result = timeout(IO_TIMEOUT, client.connect()) => result,
            };
            if connected {
                self.health.reconnect_count += 1;
            }
            connected = true;
            match connection {
                Ok(Ok((mut socket, _))) => {
                    let before = self.health.records;
                    let outcome = tokio::select! {
                        biased;
                        () = &mut stop => None,
                        outcome = self.session(&mut socket) => Some(outcome),
                    };
                    let _close = timeout(IO_TIMEOUT, socket.close()).await;
                    match outcome.transpose()? {
                        None => {
                            self.gap(GapReason::CaptureBoundary)?;
                            self.set_state("stopped");
                            return Ok(self.health);
                        }
                        Some(Stop::Gap(reason)) => self.gap(reason)?,
                        Some(Stop::Blocked(reason)) => {
                            self.gap(GapReason::Disconnect)?;
                            return Ok(self.blocked(reason));
                        }
                    }
                    // A session that recorded data resets the backoff.
                    if self.health.records > before {
                        failures = 0;
                    }
                }
                Ok(Err(Error::Upgrade(upgrade::Error::DidNotSwitchProtocols(status)))) => {
                    match status {
                        418 => return Ok(self.blocked("http_418")),
                        429 => return Ok(self.blocked("http_429")),
                        451 => return Ok(self.blocked("http_451")),
                        _ => self.gap(GapReason::Disconnect)?,
                    }
                }
                _ => self.gap(GapReason::Disconnect)?,
            }
            failures += 1;
            if attempts.is_some_and(|limit| failures >= limit) {
                self.set_state("budget_exhausted");
                return Ok(self.health);
            }
            self.set_state("reconnecting");
            let ceiling = 1_000_u64 << (failures - 1).min(5);
            let delay = Duration::from_millis(fastrand::u64(ceiling / 2..=ceiling));
            tokio::select! {
                biased;
                () = &mut stop => break,
                () = sleep(delay) => {}
            }
        }
        self.set_state("stopped");
        Ok(self.health)
    }
}

async fn send(socket: &mut Socket, message: Message) -> bool {
    matches!(timeout(IO_TIMEOUT, socket.send(message)).await, Ok(Ok(())))
}

fn client(endpoint: &str, max_frame: usize) -> crate::Result<ClientBuilder<'_>> {
    Ok(ClientBuilder::new()
        .uri(endpoint)?
        .limits(Limits::default().max_payload_len(Some(max_frame))))
}

/// Starts one thread per enabled venue instrument. Each streams until the process exits
/// or the venue blocks it. Health is published to `sources.streams`.
pub(crate) fn start(root: &Path, sources: &Sources) -> crate::Result<()> {
    for (venue, source) in sources.venues.iter().filter(|(_, source)| source.real) {
        for instrument in &source.instruments {
            let (root, sources) = (root.to_path_buf(), sources.clone());
            let (venue, instrument) = (venue.clone(), instrument.clone());
            drop(
                thread::Builder::new()
                    .name(format!("live-{venue}-{instrument}"))
                    .spawn(move || {
                        let result = (|| -> crate::Result<Health> {
                            let capture = Capture::new(&root, &sources, &venue, &instrument)?;
                            let (endpoint, max_frame) =
                                (capture.endpoint.clone(), capture.max_frame);
                            tokio::runtime::Builder::new_current_thread()
                                .enable_all()
                                .build()?
                                .block_on(capture.run(
                                    client(&endpoint, max_frame)?,
                                    std::future::pending(),
                                    None,
                                ))
                        })();
                        if let Err(error) = result {
                            eprintln!("live stream {venue}/{instrument} stopped: {error}");
                            sources.streams.set(
                                &venue,
                                &instrument,
                                Health {
                                    state: "blocked",
                                    blocked_reason: Some("stream_error"),
                                    ..Health::default()
                                },
                            );
                        }
                    })?,
            );
        }
    }
    Ok(())
}

/// Bounded capture of one Bitget instrument for the operator CLI.
pub(crate) fn record(
    root: &Path,
    sources: &Sources,
    instrument: &str,
    seconds: u64,
) -> crate::Result<Health> {
    if !sources
        .venues
        .get("bitget")
        .is_some_and(|source| source.real)
        || !sources.supports("bitget", instrument)
        || !(1..=300).contains(&seconds)
    {
        return Err(
            "Bitget recording requires an enabled instrument and duration of 1–300 seconds".into(),
        );
    }
    let _archive = crate::mock::prepare(root, &root.join(ARCHIVE), false)?;
    let capture = Capture::new(root, sources, "bitget", instrument)?;
    let (endpoint, max_frame) = (capture.endpoint.clone(), capture.max_frame);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        #[cfg(unix)]
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        #[cfg(unix)]
        let terminate = terminate.recv();
        #[cfg(not(unix))]
        let terminate = std::future::pending::<Option<()>>();
        let duration = Duration::from_secs(seconds);
        let started = SystemTime::now();
        let mut wall_clock = interval(Duration::from_secs(1));
        let wall_limit = async {
            loop {
                wall_clock.tick().await;
                if started
                    .elapsed()
                    .map_or(true, |elapsed| elapsed >= duration)
                {
                    break;
                }
            }
        };
        let stop = async {
            tokio::select! {
                () = sleep(duration) => {}
                () = wall_limit => {}
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate => {}
            }
        };
        capture
            .run(client(&endpoint, max_frame)?, stop, Some(ATTEMPTS))
            .await
    })
}

#[cfg(test)]
mod tests;
