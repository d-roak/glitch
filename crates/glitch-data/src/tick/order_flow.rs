//! Receipt-time features over one market and one continuous recording segment.

use std::{cmp::Ordering, fmt};

use bigdecimal::BigDecimal;

const PROBE_DELAY_MS: u64 = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowError {
    InvalidWindow,
    InvalidBook,
    ReceiptOrder,
    InvalidTrade,
}

impl fmt::Display for FlowError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidWindow => "window requires positive duration and delay of at least 1000 ms plus measured latency",
            Self::InvalidBook => "book must have one or five ordered, uncrossed levels with positive prices and sizes",
            Self::ReceiptOrder => "book snapshots must be ordered by receipt time",
            Self::InvalidTrade => "trade size must be positive",
        })
    }
}

impl std::error::Error for FlowError {}

/// Maximum number of delayed windows in one replay batch.
pub const MAX_BATCH_DECISIONS: usize = 32;

/// Shared half-open receipt window `(start_ms, cutoff_ms]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    start_ms: u64,
    cutoff_ms: u64,
}

impl Window {
    /// Build a Hyperliquid window with an explicit measured latency allowance.
    pub fn new(
        decision_ms: u64,
        width_ms: u64,
        delay_ms: u64,
        measured_latency_ms: u64,
    ) -> Result<Self, FlowError> {
        let minimum_delay = PROBE_DELAY_MS
            .checked_add(measured_latency_ms)
            .ok_or(FlowError::InvalidWindow)?;
        if width_ms == 0 || delay_ms < minimum_delay {
            return Err(FlowError::InvalidWindow);
        }
        let cutoff_ms = decision_ms
            .checked_sub(delay_ms)
            .ok_or(FlowError::InvalidWindow)?;
        let start_ms = cutoff_ms
            .checked_sub(width_ms)
            .ok_or(FlowError::InvalidWindow)?;
        Ok(Self {
            start_ms,
            cutoff_ms,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Level {
    pub price: BigDecimal,
    pub size: BigDecimal,
}

/// Best price first on each side. Use one level for BBO or five for fast L2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book<const N: usize> {
    pub bids: [Level; N],
    pub asks: [Level; N],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot<const N: usize> {
    pub receipt_ms: u64,
    pub book: Book<N>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderFlow<const N: usize> {
    pub approximate: bool,
    /// Per-rank event sum multiplied by the number of depth observations.
    pub normalized_numerators: [BigDecimal; N],
    /// Sum of bid and ask sizes across in-window updates and all ranks.
    /// Divide each numerator by this value to normalize by average depth.
    pub depth_denominator: BigDecimal,
}

fn validate_book<const N: usize>(book: &Book<N>) -> Result<(), FlowError> {
    let zero = BigDecimal::default();
    if book
        .bids
        .first()
        .zip(book.asks.first())
        .is_none_or(|(bid, ask)| bid.price >= ask.price)
        || book
            .bids
            .iter()
            .chain(&book.asks)
            .any(|level| level.price <= zero || level.size <= zero)
        || !book
            .bids
            .iter()
            .zip(book.bids.iter().skip(1))
            .all(|(left, right)| left.price > right.price)
        || !book
            .asks
            .iter()
            .zip(book.asks.iter().skip(1))
            .all(|(left, right)| left.price < right.price)
    {
        return Err(FlowError::InvalidBook);
    }
    Ok(())
}

fn queue_flow(previous: &Level, current: &Level, improvement: Ordering) -> BigDecimal {
    match current.price.cmp(&previous.price) {
        Ordering::Equal => &current.size - &previous.size,
        direction if direction == improvement => current.size.clone(),
        _ => -&previous.size,
    }
}

/// Compute snapshot OFI from one validated BBO or fast-book stream. The caller
/// must supply continuous, fresh coverage across the window and its predecessor
/// and retain recorder order for equal receipt times. Returns no feature if the
/// predecessor or a subsequent in-window update is missing.
pub fn order_flow<const N: usize>(
    window: Window,
    snapshots: &[Snapshot<N>],
) -> Result<Option<OrderFlow<N>>, FlowError> {
    if !matches!(N, 1 | 5) {
        return Err(FlowError::InvalidBook);
    }
    let mut previous: Option<&Snapshot<N>> = None;
    let mut sums = std::array::from_fn(|_| BigDecimal::default());
    let mut depth = BigDecimal::default();
    let mut updates = 0;
    for snapshot in snapshots
        .iter()
        .filter(|row| row.receipt_ms <= window.cutoff_ms)
    {
        validate_book(&snapshot.book)?;
        if previous.is_some_and(|last| last.receipt_ms > snapshot.receipt_ms) {
            return Err(FlowError::ReceiptOrder);
        }
        if snapshot.receipt_ms > window.start_ms {
            let Some(last) = previous else {
                return Ok(None);
            };
            for ((sum, (bid, ask)), (old_bid, old_ask)) in sums
                .iter_mut()
                .zip(snapshot.book.bids.iter().zip(&snapshot.book.asks))
                .zip(last.book.bids.iter().zip(&last.book.asks))
            {
                *sum += queue_flow(old_bid, bid, Ordering::Greater)
                    - queue_flow(old_ask, ask, Ordering::Less);
                depth += &bid.size + &ask.size;
            }
            updates += 1u64;
        }
        previous = Some(snapshot);
    }
    Ok((updates > 0).then(|| OrderFlow {
        approximate: true,
        normalized_numerators: sums
            .map(|sum| sum * BigDecimal::from(updates) * BigDecimal::from(2 * N as u64)),
        depth_denominator: depth,
    }))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trade<'a> {
    pub receipt_ms: u64,
    pub side: &'a str,
    pub size: BigDecimal,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TradeFlow {
    pub buy_volume: BigDecimal,
    pub sell_volume: BigDecimal,
    pub unknown_side_count: usize,
}

impl TradeFlow {
    pub fn signed_volume(&self) -> BigDecimal {
        &self.buy_volume - &self.sell_volume
    }

    /// The denominator for TFI. Zero means the ratio is unavailable.
    pub fn classified_volume(&self) -> BigDecimal {
        &self.buy_volume + &self.sell_volume
    }
}

/// Accumulate one deduplicated trade stream with continuous coverage. Receipt
/// time orders the window only. Ties need no trade-ID ordering.
pub fn trade_flow(window: Window, trades: &[Trade<'_>]) -> Result<TradeFlow, FlowError> {
    let mut flow = TradeFlow::default();
    let zero = BigDecimal::default();
    for trade in trades
        .iter()
        .filter(|row| window.start_ms < row.receipt_ms && row.receipt_ms <= window.cutoff_ms)
    {
        if trade.size <= zero {
            return Err(FlowError::InvalidTrade);
        }
        match trade.side {
            "B" => flow.buy_volume += &trade.size,
            "A" => flow.sell_volume += &trade.size,
            _ => flow.unknown_side_count += 1,
        }
    }
    Ok(flow)
}
