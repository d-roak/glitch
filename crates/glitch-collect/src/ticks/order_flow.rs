//! Delayed features computed during a verified, local archive scan.

use std::{
    collections::{BTreeMap, VecDeque},
    path::Path,
};

use glitch_data::tick::order_flow::{
    Book, FlowError, Level, OrderFlow, Snapshot, Trade, TradeFlow, Window, order_flow, trade_flow,
};
use serde_json::Value;

use super::{
    ArchiveError, VerifiedArchive,
    archive::{Event, scan_archive},
};

pub use glitch_data::tick::order_flow::MAX_BATCH_DECISIONS;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    #[error(transparent)]
    Flow(#[from] FlowError),
    #[error(
        "request requires a market, one or five ranks, and positive quote gap and source age limits"
    )]
    Request,
    #[error(
        "batch requires 1 to 32 decisions for one market with strictly increasing decision times and cutoffs"
    )]
    Schedule,
}

#[derive(Debug, Clone, Copy)]
pub struct FlowRequest<'a> {
    pub coin: &'a str,
    pub decision_ms: u64,
    pub width_ms: u64,
    pub delay_ms: u64,
    pub measured_latency_ms: u64,
    pub max_quote_gap_ms: u64,
    pub max_source_age_ms: u64,
    pub max_clock_divergence_ms: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Features<const N: usize> {
    pub book: OrderFlow<N>,
    /// Last qualified quote at or before the delayed cutoff.
    pub cutoff_snapshot: Snapshot<N>,
    pub trades: TradeFlow,
    /// Repeated trade receipts within the feature window.
    pub duplicate_trades: usize,
}

#[derive(Debug)]
pub struct Replay<const N: usize> {
    pub archive: VerifiedArchive,
    /// Unavailable when the two streams cannot cover the delayed window.
    pub features: Option<Features<N>>,
}

#[derive(Debug)]
pub struct ReplayRow<const N: usize> {
    pub decision_ms: u64,
    pub features: Option<Features<N>>,
}

#[derive(Debug)]
pub struct BatchReplay<const N: usize> {
    pub archive: VerifiedArchive,
    pub rows: Vec<ReplayRow<N>>,
}

struct Segment<const N: usize> {
    anchor: (u64, u64),
    last_receipt: u64,
    connection: u64,
    trades_ack_ms: Option<u64>,
    last_source_ms: Option<u64>,
    books: Vec<Snapshot<N>>,
    seen: BTreeMap<(u64, u64), Value>,
    trades: Vec<(u64, Value)>,
    duplicate_trades: usize,
}

impl<const N: usize> Segment<N> {
    fn new(event: &Event<'_>) -> Self {
        Self {
            anchor: (event.received_ms, event.monotonic_ns),
            last_receipt: event.received_ms,
            connection: event.connection,
            trades_ack_ms: None,
            last_source_ms: None,
            books: Vec::new(),
            seen: BTreeMap::new(),
            trades: Vec::new(),
            duplicate_trades: 0,
        }
    }

    fn clock_valid(&self, event: &Event<'_>, tolerance_ms: u64) -> bool {
        event.received_ms >= self.last_receipt
            && (event.received_ms - self.anchor.0)
                .abs_diff((event.monotonic_ns - self.anchor.1) / 1_000_000)
                <= tolerance_ms
    }

    fn record_book(
        &mut self,
        received: u64,
        source: u64,
        book: Option<Book<N>>,
        start: u64,
        request: FlowRequest<'_>,
    ) {
        if received <= start
            || self
                .books
                .last()
                .is_some_and(|last| received - last.receipt_ms > request.max_quote_gap_ms)
        {
            self.books.clear();
        }
        let Some(book) = book.filter(|_| {
            fresh(received, source, request.max_source_age_ms)
                && self.last_source_ms.is_none_or(|last| source >= last)
        }) else {
            self.books.clear();
            return;
        };
        self.last_source_ms = Some(source);
        self.books.push(Snapshot {
            receipt_ms: received,
            book,
        });
    }

    fn record_trades(
        &mut self,
        data: &Value,
        received: u64,
        start: u64,
        max_age: u64,
    ) -> Result<bool, ArchiveError> {
        let Value::Array(rows) = data else {
            return Err(ArchiveError::Invalid("validated trade list missing"));
        };
        for trade in rows {
            let time = trade
                .get("time")
                .and_then(Value::as_u64)
                .ok_or(ArchiveError::Invalid("validated trade time missing"))?;
            let tid = trade
                .get("tid")
                .and_then(Value::as_u64)
                .ok_or(ArchiveError::Invalid("validated trade ID missing"))?;
            if let Some(first) = self.seen.get(&(time, tid)) {
                if first != trade {
                    return Err(ArchiveError::Invalid(
                        "conflicting payloads for a trade identity",
                    ));
                }
                self.duplicate_trades += usize::from(received > start);
            } else {
                if received > start && !fresh(received, time, max_age) {
                    return Ok(false);
                }
                if received > start {
                    self.trades.push((received, trade.clone()));
                }
                self.seen.insert((time, tid), trade.clone());
            }
        }
        Ok(true)
    }

    fn finish(
        self,
        window: Window,
        start: u64,
        cutoff: u64,
        request: FlowRequest<'_>,
    ) -> Result<Option<Features<N>>, Error> {
        let Some(cutoff_snapshot) = self.books.last() else {
            return Ok(None);
        };
        if self.trades_ack_ms.is_none_or(|ack| ack > start)
            || cutoff - cutoff_snapshot.receipt_ms > request.max_quote_gap_ms
            || self
                .last_source_ms
                .is_none_or(|source| !fresh(cutoff, source, request.max_source_age_ms))
        {
            return Ok(None);
        }
        let Some(book) = order_flow(window, &self.books)? else {
            return Ok(None);
        };
        let trades = self
            .trades
            .iter()
            .map(|(receipt_ms, trade)| {
                Ok(Trade {
                    receipt_ms: *receipt_ms,
                    side: trade
                        .get("side")
                        .and_then(Value::as_str)
                        .ok_or(ArchiveError::Invalid("validated trade side missing"))?,
                    size: text(trade, "sz")?
                        .parse()
                        .map_err(|_| ArchiveError::Invalid("validated trade size is invalid"))?,
                })
            })
            .collect::<Result<Vec<_>, ArchiveError>>()?;
        Ok(Some(Features {
            book,
            cutoff_snapshot: cutoff_snapshot.clone(),
            trades: trade_flow(window, &trades)?,
            duplicate_trades: self.duplicate_trades,
        }))
    }
}

fn fresh(receipt: u64, source: u64, max_age: u64) -> bool {
    receipt
        .checked_sub(source)
        .is_some_and(|age| age <= max_age)
}

fn text(row: &Value, field: &str) -> Result<String, ArchiveError> {
    row.get(field)
        .and_then(Value::as_str)
        .map(|value| value.trim().replace('_', ""))
        .ok_or(ArchiveError::Invalid("validated decimal field missing"))
}

fn level(row: &Value) -> Result<Level, ArchiveError> {
    let bad_decimal = ArchiveError::Invalid("invalid validated book decimal");
    Ok(Level {
        price: text(row, "px")?.parse().map_err(|_| bad_decimal)?,
        size: text(row, "sz")?
            .parse()
            .map_err(|_| ArchiveError::Invalid("invalid validated book decimal"))?,
    })
}

pub(super) fn decode_book<const N: usize>(data: &Value) -> Result<Option<Book<N>>, ArchiveError> {
    let (bids, asks) = if N == 1 {
        let pair = data
            .get("bbo")
            .ok_or(ArchiveError::Invalid("validated BBO missing"))?;
        let (Some(bid), Some(ask)) = (
            pair.get(0).filter(|v| !v.is_null()),
            pair.get(1).filter(|v| !v.is_null()),
        ) else {
            return Ok(None);
        };
        (vec![level(bid)?], vec![level(ask)?])
    } else {
        if data.get("fast").and_then(Value::as_bool) != Some(true) {
            return Ok(None);
        }
        let pair = data
            .get("levels")
            .ok_or(ArchiveError::Invalid("validated depth missing"))?;
        let side = |index: usize| {
            pair.get(index)
                .and_then(Value::as_array)
                .ok_or(ArchiveError::Invalid("validated book side missing"))?
                .iter()
                .map(level)
                .collect::<Result<Vec<_>, _>>()
        };
        (side(0)?, side(1)?)
    };
    if bids
        .first()
        .zip(asks.first())
        .is_none_or(|(bid, ask)| bid.price >= ask.price)
    {
        return Ok(None);
    }
    let (Ok(bids), Ok(asks)) = (bids.try_into(), asks.try_into()) else {
        return Ok(None);
    };
    Ok(Some(Book { bids, asks }))
}

struct Pending<'a, const N: usize> {
    request: FlowRequest<'a>,
    window: Window,
    start: u64,
    cutoff: u64,
    segment: Option<Segment<N>>,
}

impl<'a, const N: usize> Pending<'a, N> {
    fn new(request: FlowRequest<'a>) -> Result<Self, Error> {
        if !matches!(N, 1 | 5)
            || request.coin.is_empty()
            || request.max_quote_gap_ms == 0
            || request.max_source_age_ms == 0
        {
            return Err(Error::Request);
        }
        let window = Window::new(
            request.decision_ms,
            request.width_ms,
            request.delay_ms,
            request.measured_latency_ms,
        )?;
        let cutoff = request.decision_ms - request.delay_ms;
        Ok(Self {
            request,
            window,
            start: cutoff - request.width_ms,
            cutoff,
            segment: None,
        })
    }

    fn observe(&mut self, event: &Event<'_>) -> Result<(), ArchiveError> {
        let request = self.request;
        if event.kind == "connected" {
            self.segment = Some(Segment::new(event));
        } else if event.kind != "message" {
            self.segment = None;
        }
        let Some(current) = &mut self.segment else {
            return Ok(());
        };
        if event.connection != current.connection
            || !current.clock_valid(event, request.max_clock_divergence_ms)
        {
            self.segment = None;
            return Ok(());
        }
        current.last_receipt = event.received_ms;
        let Some(message) = event
            .message
            .as_ref()
            .filter(|message| message.coin.as_deref() == Some(request.coin))
        else {
            return Ok(());
        };
        let data = message
            .payload
            .get("data")
            .ok_or(ArchiveError::Invalid("validated message data missing"))?;
        match message.channel.as_str() {
            "subscriptionResponse"
                if data.pointer("/subscription/type").and_then(Value::as_str) == Some("trades") =>
            {
                current.trades_ack_ms.get_or_insert(event.received_ms);
            }
            "trades" if current.trades_ack_ms.is_some() => {
                if !current.record_trades(
                    data,
                    event.received_ms,
                    self.start,
                    request.max_source_age_ms,
                )? {
                    self.segment = None;
                }
            }
            "bbo" | "l2Book" if (N == 1) == (message.channel == "bbo") => {
                let source = message
                    .source_ms
                    .ok_or(ArchiveError::Invalid("validated book time missing"))?;
                let book = decode_book(data)?;
                current.record_book(event.received_ms, source, book, self.start, request);
            }
            _ => {}
        }
        Ok(())
    }

    fn finish(self) -> Result<ReplayRow<N>, Error> {
        let features = self
            .segment
            .map(|segment| segment.finish(self.window, self.start, self.cutoff, self.request))
            .transpose()?
            .flatten();
        Ok(ReplayRow {
            decision_ms: self.request.decision_ms,
            features,
        })
    }
}

/// Replay a single decision using BBO for one rank or fast L2 for five ranks.
/// Whole-archive integrity is checked before any results are returned.
pub fn replay_order_flow<const N: usize>(
    capture: &Path,
    request: FlowRequest<'_>,
) -> Result<Replay<N>, Error> {
    let BatchReplay { archive, mut rows } =
        replay_order_flow_batch(capture, std::slice::from_ref(&request))?;
    let row = rows.pop().ok_or(Error::Schedule)?;
    Ok(Replay {
        archive,
        features: row.features,
    })
}

/// Replay a bounded schedule for one market and book channel in one verified scan.
/// Each row is finalized on the first receipt strictly after its cutoff, including
/// when the clock later moves backward. Every archive record is still verified.
pub fn replay_order_flow_batch<const N: usize>(
    capture: &Path,
    requests: &[FlowRequest<'_>],
) -> Result<BatchReplay<N>, Error> {
    if requests.is_empty() || requests.len() > MAX_BATCH_DECISIONS {
        return Err(Error::Schedule);
    }
    let mut pending = requests
        .iter()
        .copied()
        .map(Pending::new)
        .collect::<Result<VecDeque<_>, _>>()?;
    let last = pending.back().ok_or(Error::Schedule)?;
    let coins = [last.request.coin];
    let scope = (coins.as_slice(), last.cutoff);
    if pending
        .iter()
        .zip(pending.iter().skip(1))
        .any(|(left, right)| {
            left.request.coin != right.request.coin
                || left.request.decision_ms >= right.request.decision_ms
                || left.cutoff >= right.cutoff
        })
    {
        return Err(Error::Schedule);
    }

    let mut rows = Vec::with_capacity(requests.len());
    let archive = scan_archive(capture, Some(scope), &mut |event| {
        while pending
            .front()
            .is_some_and(|row| row.cutoff < event.received_ms)
        {
            if let Some(row) = pending.pop_front() {
                rows.push(row.finish());
            }
        }
        for row in &mut pending {
            row.observe(&event)?;
        }
        Ok(())
    })?;
    rows.extend(pending.into_iter().map(Pending::finish));
    Ok(BatchReplay {
        archive,
        rows: rows.into_iter().collect::<Result<_, _>>()?,
    })
}
