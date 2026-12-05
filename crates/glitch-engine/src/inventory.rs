//! Offline reconstruction of normalized public-wallet records.
//!
//! Trade identifiers provide a stable presentation order within a timestamp.
//! Episodes affected by that order are excluded from descriptive statistics.

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::RangeInclusive,
};

use glitch_num::{Dec, NumError, py_context::PyContext};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Buy,
    Sell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    OpenLong,
    OpenShort,
    CloseLong,
    CloseShort,
    LongToShort,
    ShortToLong,
    LiquidatedLong,
    LiquidatedShort,
    SpotBuy,
    SpotSell,
    SpotDustConversion,
}

#[derive(Debug, Clone, Copy)]
pub struct Fill<'a> {
    pub coin: &'a str,
    pub time_ms: u64,
    pub tid: u64,
    pub oid: u64,
    pub start: Dec,
    pub size: Dec,
    pub side: Side,
    pub direction: Direction,
    pub closed_pnl: Dec,
    pub fee: Dec,
    pub builder_fee: Dec,
    pub fee_token: &'a str,
}

#[derive(Debug, Clone, Copy)]
pub struct Funding<'a> {
    pub coin: &'a str,
    pub time_ms: u64,
    pub position: Dec,
    pub usdc: Dec,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidWindow,
    TooManyRecords,
    InvalidFill,
    InvalidFunding,
    DuplicateFill,
    DuplicateFunding,
    Arithmetic(NumError),
}

impl From<NumError> for Error {
    fn from(error: NumError) -> Self {
        Self::Arithmetic(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exclusion {
    Spot,
    OtherDex,
    NonUsdcFee,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    LeftCensored,
    RightCensored,
    SequenceGap,
    SameTimestampOrder,
    FlipNotSplit,
    UnsupportedFill,
    BuilderFeeInclusionUnknown,
    FundingFillTimestampOrder,
    FundingPositionMismatch,
}

#[derive(Debug)]
pub struct Cash {
    pub closed_pnl: Dec,
    pub fee: Dec,
    pub builder_fee: Dec,
    pub funding: Dec,
}

impl Cash {
    pub fn reported_fee_net(&self) -> Result<Dec, NumError> {
        let context = PyContext::half_even(80)?;
        context.add(&context.sub(&self.closed_pnl, &self.fee)?, &self.funding)
    }

    pub fn net_if_builder_fee_additional(&self) -> Result<Dec, NumError> {
        let context = PyContext::half_even(80)?;
        let net = context.sub(&self.closed_pnl, &self.fee)?;
        context.add(&context.sub(&net, &self.builder_fee)?, &self.funding)
    }
}

#[derive(Debug)]
pub struct Episode {
    pub start_ms: u64,
    pub end_ms: u64,
    pub start_position: Dec,
    pub end_position: Dec,
    pub fill_count: usize,
    pub funding_count: usize,
    pub reasons: BTreeSet<Reason>,
    pub cash: Cash,
}

#[derive(Debug)]
pub struct Gap {
    pub previous_time_ms: u64,
    pub next_time_ms: u64,
    pub expected_position: Dec,
    pub reported_start_position: Dec,
    pub possible_ordering_artifact: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct TimestampGroup {
    pub time_ms: u64,
    pub ids: Vec<(u64, u64)>,
}

#[derive(Debug)]
pub struct Coin {
    pub fill_count: usize,
    pub funding_count: usize,
    pub first_position: Option<Dec>,
    pub last_position: Option<Dec>,
    pub same_timestamp_groups: Vec<TimestampGroup>,
    pub gaps: Vec<Gap>,
    pub episodes: Vec<Episode>,
    pub cash: Cash,
}

#[derive(Debug)]
pub struct Reconstruction<'a> {
    pub coins: BTreeMap<&'a str, Coin>,
    pub excluded_fills: Vec<(Fill<'a>, Exclusion)>,
    pub excluded_funding: Vec<(Funding<'a>, Exclusion)>,
    /// Inclusive extents of all returned records, including excluded records.
    pub fill_extent: Option<RangeInclusive<u64>>,
    pub funding_extent: Option<RangeInclusive<u64>>,
    pub possible_fill_truncation: bool,
    pub possible_funding_truncation: bool,
}

impl Reconstruction<'_> {
    pub const fn live_eligible(&self) -> bool {
        false
    }
}

#[derive(Clone, Copy)]
struct Transition<'a> {
    fill: Fill<'a>,
    end: Dec,
    flip: bool,
}

#[derive(Default)]
struct CoinRecords<'a> {
    fills: Vec<Transition<'a>>,
    funding: Vec<Funding<'a>>,
    unsupported: BTreeSet<u64>,
}

fn spot(coin: &str) -> bool {
    coin.starts_with('@') || coin.contains('/')
}

fn market_exclusion(coin: &str) -> Option<Exclusion> {
    if spot(coin) {
        Some(Exclusion::Spot)
    } else if coin.contains(':') {
        Some(Exclusion::OtherDex)
    } else {
        None
    }
}

fn valid_symbol(symbol: &str, first_extra: &str, extra: &str, max_len: usize) -> bool {
    let mut chars = symbol.chars();
    symbol.len() <= max_len
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || first_extra.contains(c))
        && chars.all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
}

fn fill_exclusion(fill: Fill<'_>) -> Option<Exclusion> {
    if matches!(fill.direction, Direction::SpotBuy | Direction::SpotSell) {
        Some(Exclusion::Spot)
    } else {
        market_exclusion(fill.coin).or((fill.fee_token != "USDC").then_some(Exclusion::NonUsdcFee))
    }
}

fn transition<'a>(
    fill: Fill<'a>,
    window: &RangeInclusive<u64>,
    context: PyContext,
    zero: Dec,
) -> Result<(Transition<'a>, Option<Exclusion>), Error> {
    if !window.contains(&fill.time_ms)
        || fill.tid > i64::MAX as u64
        || fill.oid > i64::MAX as u64
        || !valid_symbol(fill.coin, "@", "@._:/-", 80)
        || !valid_symbol(fill.fee_token, "", "._-", 32)
        || fill.size.compare(&zero).is_le()
        || fill.builder_fee.compare(&zero).is_lt()
        || (fill.direction == Direction::SpotDustConversion && !spot(fill.coin))
    {
        return Err(Error::InvalidFill);
    }
    let end = match fill.side {
        Side::Buy => context.add(&fill.start, &fill.size)?,
        Side::Sell => context.sub(&fill.start, &fill.size)?,
    };
    let flip = fill.start.compare(&zero).is_ne()
        && end.compare(&zero).is_ne()
        && (fill.start.compare(&zero).is_gt()) != (end.compare(&zero).is_gt());
    let exclusion = fill_exclusion(fill);
    if exclusion.is_none() {
        let opening = fill.start.compare(&zero).is_eq()
            || (!flip
                && match fill.side {
                    Side::Buy => fill.start.compare(&zero).is_gt(),
                    Side::Sell => fill.start.compare(&zero).is_lt(),
                });
        let (expected, liquidation) = if flip {
            (
                if end.compare(&zero).is_gt() {
                    Direction::ShortToLong
                } else {
                    Direction::LongToShort
                },
                None,
            )
        } else if opening {
            (
                if end.compare(&zero).is_gt() {
                    Direction::OpenLong
                } else {
                    Direction::OpenShort
                },
                None,
            )
        } else if fill.start.compare(&zero).is_gt() {
            (Direction::CloseLong, Some(Direction::LiquidatedLong))
        } else {
            (Direction::CloseShort, Some(Direction::LiquidatedShort))
        };
        if !valid_symbol(fill.coin, "", "._-", 32)
            || (fill.direction != expected && Some(fill.direction) != liquidation)
            || (opening && fill.closed_pnl.compare(&zero).is_ne())
        {
            return Err(Error::InvalidFill);
        }
    }
    Ok((Transition { fill, end, flip }, exclusion))
}

fn cash(
    rows: &[Transition<'_>],
    events: impl IntoIterator<Item = Dec>,
    context: PyContext,
    zero: Dec,
) -> Result<Cash, NumError> {
    let mut total = Cash {
        closed_pnl: zero,
        fee: zero,
        builder_fee: zero,
        funding: zero,
    };
    for row in rows {
        total.closed_pnl = context.add(&total.closed_pnl, &row.fill.closed_pnl)?;
        total.fee = context.add(&total.fee, &row.fill.fee)?;
        total.builder_fee = context.add(&total.builder_fee, &row.fill.builder_fee)?;
    }
    for event in events {
        total.funding = context.add(&total.funding, &event)?;
    }
    Ok(total)
}

fn extent(times: impl Iterator<Item = u64>) -> Option<RangeInclusive<u64>> {
    times
        .map(|time| (time, time))
        .reduce(|(first, last), (time, _)| (first.min(time), last.max(time)))
        .map(|(first, last)| first..=last)
}

/// Reconstruct native perpetual inventory over an inclusive archive window.
/// DTOs contain normalized decimal values. Raw JSON shape and source provenance
/// belong to the archive reader. An empty funding slice carries no coverage claim.
pub fn reconstruct<'a>(
    window: RangeInclusive<u64>,
    fills: &[Fill<'a>],
    funding: &[Funding<'a>],
) -> Result<Reconstruction<'a>, Error> {
    if window.start() >= window.end() || *window.end() > i64::MAX as u64 {
        return Err(Error::InvalidWindow);
    }
    if fills.len() > 2000 || funding.len() > 500 {
        return Err(Error::TooManyRecords);
    }
    let zero = Dec::parse("0")?;
    let context = PyContext::half_even(80)?;
    let mut inputs = BTreeMap::<_, CoinRecords<'_>>::new();
    let mut identities = BTreeSet::new();
    let mut settlements = BTreeSet::new();
    let mut result = Reconstruction {
        coins: BTreeMap::new(),
        excluded_fills: Vec::new(),
        excluded_funding: Vec::new(),
        fill_extent: extent(fills.iter().map(|fill| fill.time_ms)),
        funding_extent: extent(funding.iter().map(|event| event.time_ms)),
        possible_fill_truncation: fills.len() == 2000,
        possible_funding_truncation: funding.len() == 500,
    };
    for &fill in fills {
        let (row, exclusion) = transition(fill, &window, context, zero)?;
        if !identities.insert((fill.coin, fill.tid, fill.oid)) {
            return Err(Error::DuplicateFill);
        }
        let coin = inputs.entry(fill.coin).or_default();
        if let Some(reason) = exclusion {
            coin.unsupported.insert(fill.time_ms);
            result.excluded_fills.push((fill, reason));
        } else {
            coin.fills.push(row);
        }
    }
    for &event in funding {
        if !window.contains(&event.time_ms) || !valid_symbol(event.coin, "@", "@._:/-", 80) {
            return Err(Error::InvalidFunding);
        }
        if !settlements.insert((event.coin, event.time_ms)) {
            return Err(Error::DuplicateFunding);
        }
        if let Some(reason) = market_exclusion(event.coin) {
            result.excluded_funding.push((event, reason));
        } else {
            inputs.entry(event.coin).or_default().funding.push(event);
        }
    }
    for (coin, records) in inputs {
        if !records.fills.is_empty() || !records.funding.is_empty() {
            result
                .coins
                .insert(coin, reconstruct_coin(records, context, zero)?);
        }
    }
    Ok(result)
}

fn reconstruct_coin(
    mut records: CoinRecords<'_>,
    context: PyContext,
    zero: Dec,
) -> Result<Coin, NumError> {
    records
        .fills
        .sort_unstable_by_key(|row| (row.fill.time_ms, row.fill.tid, row.fill.oid));
    records.funding.sort_unstable_by_key(|event| event.time_ms);
    let rows = &records.fills;
    let same_timestamp_groups: Vec<_> = rows
        .chunk_by(|a, b| a.fill.time_ms == b.fill.time_ms)
        .filter_map(|group| {
            let first = group.first()?;
            (group.len() > 1).then(|| TimestampGroup {
                time_ms: first.fill.time_ms,
                ids: group
                    .iter()
                    .map(|row| (row.fill.tid, row.fill.oid))
                    .collect(),
            })
        })
        .collect();
    let ambiguous: BTreeSet<_> = same_timestamp_groups
        .iter()
        .map(|group| group.time_ms)
        .collect();
    let mut output = Coin {
        fill_count: rows.len(),
        funding_count: records.funding.len(),
        first_position: rows.first().map(|row| row.fill.start),
        last_position: rows.last().map(|row| row.end),
        cash: cash(
            rows,
            records.funding.iter().map(|event| event.usdc),
            context,
            zero,
        )?,
        same_timestamp_groups,
        gaps: Vec::new(),
        episodes: Vec::new(),
    };
    let mut previous: Option<Transition<'_>> = None;
    let mut current = Vec::new();
    let mut starts_after_gap = false;
    for &row in rows {
        if let Some(prior) = previous
            && prior.end.compare(&row.fill.start).is_ne()
        {
            output.gaps.push(Gap {
                previous_time_ms: prior.fill.time_ms,
                next_time_ms: row.fill.time_ms,
                expected_position: prior.end,
                reported_start_position: row.fill.start,
                possible_ordering_artifact: ambiguous.contains(&prior.fill.time_ms)
                    || ambiguous.contains(&row.fill.time_ms),
            });
            if let Some(episode) = episode(&current, &records, &ambiguous, true, context, zero)? {
                output.episodes.push(episode);
            }
            current.clear();
            starts_after_gap = row.fill.start.compare(&zero).is_ne();
        }
        current.push(row);
        if row.end.compare(&zero).is_eq() {
            if let Some(episode) = episode(
                &current,
                &records,
                &ambiguous,
                starts_after_gap,
                context,
                zero,
            )? {
                output.episodes.push(episode);
            }
            current.clear();
            starts_after_gap = false;
        }
        previous = Some(row);
    }
    if let Some(episode) = episode(
        &current,
        &records,
        &ambiguous,
        starts_after_gap,
        context,
        zero,
    )? {
        output.episodes.push(episode);
    }
    Ok(output)
}

fn episode(
    rows: &[Transition<'_>],
    records: &CoinRecords<'_>,
    ambiguous: &BTreeSet<u64>,
    sequence_gap: bool,
    context: PyContext,
    zero: Dec,
) -> Result<Option<Episode>, NumError> {
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        return Ok(None);
    };
    let start_ms = first.fill.time_ms;
    let end_ms = last.fill.time_ms;
    let within = start_ms..=end_ms;
    let mut reasons: BTreeSet<_> = [
        (
            first.fill.start.compare(&zero).is_ne(),
            Reason::LeftCensored,
        ),
        (last.end.compare(&zero).is_ne(), Reason::RightCensored),
        (sequence_gap, Reason::SequenceGap),
        (
            ambiguous.range(within.clone()).next().is_some(),
            Reason::SameTimestampOrder,
        ),
        (
            records.unsupported.range(within).next().is_some(),
            Reason::UnsupportedFill,
        ),
        (rows.iter().any(|row| row.flip), Reason::FlipNotSplit),
        (
            rows.iter()
                .any(|row| row.fill.builder_fee.compare(&zero).is_ne()),
            Reason::BuilderFeeInclusionUnknown,
        ),
    ]
    .into_iter()
    .filter_map(|(applies, reason)| applies.then_some(reason))
    .collect();
    let mut allocated = Vec::new();
    let first_event = records
        .funding
        .partition_point(|event| event.time_ms < start_ms);
    for event in records
        .funding
        .iter()
        .skip(first_event)
        .take_while(|event| event.time_ms <= end_ms)
    {
        match rows.binary_search_by_key(&event.time_ms, |row| row.fill.time_ms) {
            Ok(_) => {
                reasons.insert(Reason::FundingFillTimestampOrder);
            }
            Err(index) => {
                if index
                    .checked_sub(1)
                    .and_then(|i| rows.get(i))
                    .is_some_and(|row| row.end.compare(&event.position).is_ne())
                {
                    reasons.insert(Reason::FundingPositionMismatch);
                }
                allocated.push(event.usdc);
            }
        }
    }
    Ok(Some(Episode {
        start_ms,
        end_ms,
        start_position: first.fill.start,
        end_position: last.end,
        fill_count: rows.len(),
        funding_count: allocated.len(),
        reasons,
        cash: cash(rows, allocated, context, zero)?,
    }))
}
