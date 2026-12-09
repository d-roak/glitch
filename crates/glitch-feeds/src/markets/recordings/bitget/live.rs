//! Bounded, opt-in capture of one public Bitget market.

use std::{
    future::Future,
    path::Path,
    time::{Duration, SystemTime},
};

use futures_util::{SinkExt, StreamExt};
use tokio::{
    net::TcpStream,
    time::{Instant, MissedTickBehavior, interval, sleep, timeout},
};
use tokio_websockets::{
    ClientBuilder, Error, Limits, MaybeTlsStream, Message, WebSocketStream, upgrade,
};

use super::{MAX_FRAME, Receipt, session, write_gap, write_line};
use crate::{
    http::now_ms,
    markets::recordings::{ARCHIVE, Event, GapReason, MAX_BATCH, Sources, append},
};
use serde::Serialize;
use serde_json::{json, value::RawValue};

const ENDPOINT: &str = "wss://ws.bitget.com/v3/ws/public";
const ATTEMPTS: u32 = 8;
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const HEARTBEAT: Duration = Duration::from_secs(30);
const STALE: Duration = Duration::from_secs(45);
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Default, Serialize)]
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

struct Capture<'a> {
    root: &'a Path,
    sources: &'a Sources,
    instrument: &'a str,
    batch: Vec<u8>,
    health: Health,
}

impl Capture<'_> {
    fn flush(&mut self, time: i64) -> crate::Result<()> {
        if !self.batch.is_empty() {
            append(
                self.root,
                self.sources,
                "bitget",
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
        Ok(())
    }

    async fn session(&mut self, socket: &mut Socket) -> crate::Result<GapReason> {
        let mut book = session(self.instrument, self.sources.recording.depth);
        let args = ["books", "publicTrade"]
            .map(|topic| json!({"instType": book.product, "topic": topic, "symbol": book.symbol}));
        let subscription = json!({"op": "subscribe", "args": args});
        if !send(socket, Message::text(subscription.to_string())).await {
            return Ok(GapReason::Disconnect);
        }

        let mut ticks = interval(Duration::from_secs(1));
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut last_book = Instant::now();
        let mut next_ping = last_book + HEARTBEAT;
        let mut pong_due = None;
        let (mut book_time, mut trade_time) = (None, None);
        loop {
            let frame = tokio::select! {
                biased;
                _ = ticks.tick() => {
                    let now = Instant::now();
                    self.flush(now_ms()?)?;
                    if now.duration_since(last_book) >= STALE
                        || pong_due.is_some_and(|deadline| now >= deadline)
                    {
                        return Ok(GapReason::Stale);
                    }
                    if now >= next_ping {
                        if !send(socket, Message::text("ping")).await {
                            return Ok(GapReason::Disconnect);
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
                Some(Err(Error::PayloadTooLong { .. })) => return Ok(GapReason::Overflow),
                Some(Err(Error::Protocol(_))) => return Ok(GapReason::Malformed),
                _ => return Ok(GapReason::Disconnect),
            };
            if frame.is_ping() {
                // The WebSocket transport queues the protocol pong on read.
                if !matches!(timeout(IO_TIMEOUT, socket.flush()).await, Ok(Ok(()))) {
                    return Ok(GapReason::Disconnect);
                }
                continue;
            }
            if frame.is_pong() {
                continue;
            }
            let Some(raw) = frame.as_text() else {
                return Ok(GapReason::Malformed);
            };
            if raw == "pong" {
                pong_due = None;
                continue;
            }
            let Ok(frame) = serde_json::from_str::<&RawValue>(raw) else {
                return Ok(GapReason::Malformed);
            };
            let mut reason = GapReason::Malformed;
            let Ok(records) = book.decode(&Receipt { received_ms, frame }, &mut reason) else {
                return Ok(reason);
            };
            let mut normalized = Vec::new();
            for record in &records {
                let prior = if matches!(record.event, Event::Book { .. }) {
                    last_book = Instant::now();
                    &mut book_time
                } else {
                    &mut trade_time
                };
                if record.view(book.depth).is_err() || record.venue_ms < *prior {
                    return Ok(GapReason::Malformed);
                }
                *prior = record.venue_ms;
                write_line(&mut normalized, record)?;
            }
            if normalized.len() as u64 > MAX_BATCH {
                return Ok(GapReason::Overflow);
            }
            if (self.batch.len() + normalized.len()) as u64 > MAX_BATCH {
                self.flush(received_ms)?;
            }
            if let Some(record) = records.last() {
                self.health.last_message_ms = Some(received_ms);
                self.health.latency_ms = record.venue_ms.map(|venue| received_ms - venue);
            }
            self.batch.extend(normalized);
            self.health.records += records.len();
            self.health.books += records
                .iter()
                .filter(|record| matches!(record.event, Event::Book { .. }))
                .count();
        }
    }

    async fn run(
        mut self,
        client: ClientBuilder<'_>,
        stop: impl Future<Output = ()>,
    ) -> crate::Result<Health> {
        tokio::pin!(stop);
        self.health.state = "stopped";
        self.gap(GapReason::CaptureBoundary)?;
        for attempt in 0..ATTEMPTS {
            let connection = tokio::select! {
                biased;
                () = &mut stop => return Ok(self.health),
                result = timeout(IO_TIMEOUT, client.connect()) => result,
            };
            if attempt > 0 {
                self.health.reconnect_count += 1;
            }
            match connection {
                Ok(Ok((mut socket, _))) => {
                    let outcome = tokio::select! {
                        biased;
                        () = &mut stop => None,
                        outcome = self.session(&mut socket) => Some(outcome),
                    };
                    let _close = timeout(IO_TIMEOUT, socket.close()).await;
                    let stopped = outcome.is_none();
                    let reason = match outcome {
                        Some(result) => result?,
                        None => GapReason::CaptureBoundary,
                    };
                    self.gap(reason)?;
                    if stopped {
                        return Ok(self.health);
                    }
                }
                Ok(Err(Error::Upgrade(upgrade::Error::DidNotSwitchProtocols(
                    status @ (429 | 451),
                )))) => {
                    self.health.state = "blocked";
                    self.health.blocked_reason = Some(if status == 429 {
                        "http_429"
                    } else {
                        "http_451"
                    });
                    return Ok(self.health);
                }
                _ => self.gap(GapReason::Disconnect)?,
            }
            if attempt + 1 == ATTEMPTS {
                self.health.state = "budget_exhausted";
                break;
            }
            let ceiling = 1_000_u64 << attempt.min(5);
            let delay = Duration::from_millis(fastrand::u64(ceiling / 2..=ceiling));
            tokio::select! {
                biased;
                () = &mut stop => return Ok(self.health),
                () = sleep(delay) => {}
            }
        }
        Ok(self.health)
    }
}

async fn send(socket: &mut Socket, message: Message) -> bool {
    matches!(timeout(IO_TIMEOUT, socket.send(message)).await, Ok(Ok(())))
}

fn client(endpoint: &str) -> crate::Result<ClientBuilder<'_>> {
    Ok(ClientBuilder::new()
        .uri(endpoint)?
        .limits(Limits::default().max_payload_len(Some(MAX_FRAME as usize))))
}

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
        Capture {
            root,
            sources,
            instrument,
            batch: Vec::new(),
            health: Health::default(),
        }
        .run(client(ENDPOINT)?, stop)
        .await
    })
}

#[cfg(test)]
mod tests;
