//! Receipt-delayed BTC midpoint returns, best-book OFI and forward ETH/SOL targets.

use std::cmp::Ordering;

use glitch_data::{
    lead_lag::{PairReplay, PairRequest, Quote, VerifiedArchive},
    tick::order_flow::{Window, order_flow},
};
use glitch_num::Dec;
use serde::{Deserialize, Serialize};

use super::EvidenceClass;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReturnDeclaration {
    pub request: PairRequest,
    pub decision_ms: u64,
    pub delay_ms: u64,
    pub measured_latency_ms: u64,
    /// Strictly increasing widths in milliseconds, between 1 and 30 seconds or exactly 60 seconds.
    pub lookbacks_ms: Vec<u64>,
    pub horizon_ms: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReturnReport {
    pub declaration: ReturnDeclaration,
    pub archive: VerifiedArchive,
    pub evidence_class: EvidenceClass,
    pub max_receipt_age_ms: Option<u64>,
    pub max_clock_divergence_ms: Option<u64>,
    pub trials: Vec<ReturnTrial>,
    /// Hyperliquid follower midpoint move, a venue-local proxy for external settlement prices.
    pub target: Option<MidpointReturn>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReturnTrial {
    pub lookback_ms: u64,
    /// Unavailable if the replay or either usable endpoint is missing.
    pub btc_return: Option<MidpointReturn>,
    /// Unavailable if the window lacks fresh, continuous BTC best-book data.
    pub btc_ofi: Option<BestBookOfi>,
}

/// Snapshot approximation of best-level OFI divided by average in-window depth
/// (Cont, Cucuringu and Zhang, equations 1–3, https://arxiv.org/abs/2112.13213).
/// Subtract ask queue flow from bid queue flow for each update, then sum.
/// For N updates, average side depth is the sum of the 2N displayed sizes
/// divided by 2N. Store the flow sum times 2N over the depth sum as exact
/// decimal strings. The quotient is dimensionless and uses no floats.
#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BestBookOfi {
    pub approximate: bool,
    pub normalized_numerator: String,
    pub depth_denominator: String,
}

/// Exact simple return represented as change divided by base. Both are decimal
/// strings in quote-price units. There are no statistical floats in this report.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MidpointReturn {
    pub start_receipt_ms: u64,
    pub end_receipt_ms: u64,
    pub change: String,
    pub base: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ReturnError {
    #[error("invalid delayed return windows, latency, or archive coverage limits")]
    Declaration,
    #[error("replay does not match the declared request or has unordered/out-of-window receipts")]
    Replay,
    #[error("invalid BTC best-book snapshot in the delayed feature window")]
    Book,
}

fn midpoint_return(start: &Quote, end: &Quote, zero: &Dec) -> Option<MidpointReturn> {
    let base = Dec::parse(&start.midpoint).ok()?;
    let price = Dec::parse(&end.midpoint).ok()?;
    if base.compare(zero) != Ordering::Greater || price.compare(zero) != Ordering::Greater {
        return None;
    }
    Some(MidpointReturn {
        start_receipt_ms: start.receipt_ms,
        end_receipt_ms: end.receipt_ms,
        change: price.checked_sub(&base).ok()?.to_canonical_string(),
        base: base.to_canonical_string(),
    })
}

fn as_of(quotes: &[Quote], time: u64, max_gap: u64) -> Option<&Quote> {
    let count = quotes.partition_point(|quote| quote.receipt_ms <= time);
    let quote = quotes.get(count.checked_sub(1)?)?;
    (time - quote.receipt_ms <= max_gap).then_some(quote)
}

fn delayed_ofi(
    quotes: &[Quote],
    declaration: &ReturnDeclaration,
    cutoff: u64,
    width: u64,
) -> Result<Option<BestBookOfi>, ReturnError> {
    let Some(predecessor_ms) = (cutoff - width).checked_sub(1) else {
        return Ok(None);
    };
    let anchor = quotes.partition_point(|quote| quote.receipt_ms <= predecessor_ms);
    let Some(anchor) = anchor.checked_sub(1) else {
        return Ok(None);
    };
    let end = quotes.partition_point(|quote| quote.receipt_ms < cutoff);
    let Some(rows @ [first, .., last]) = quotes.get(anchor..end) else {
        return Ok(None);
    };
    let gap = declaration.request.max_quote_gap_ms;
    if predecessor_ms - first.receipt_ms > gap
        || cutoff - 1 - last.receipt_ms > gap
        || rows
            .array_windows()
            .any(|[first, next]| next.receipt_ms - first.receipt_ms > gap)
    {
        return Ok(None);
    }
    let mut snapshots = Vec::with_capacity(rows.len());
    for quote in rows {
        let Some(book) = &quote.bbo else {
            return Ok(None);
        };
        snapshots.push(
            book.snapshot(quote.receipt_ms)
                .map_err(|_| ReturnError::Book)?,
        );
    }
    // The shared primitive uses (start, end]. Moving both integer
    // millisecond boundaries back one gives [cutoff - width, cutoff).
    let window = Window::new(
        declaration.decision_ms - 1,
        width,
        declaration.delay_ms,
        declaration.measured_latency_ms,
    )
    .map_err(|_| ReturnError::Declaration)?;
    Ok(order_flow(window, &snapshots)
        .map_err(|_| ReturnError::Book)?
        .map(|flow| BestBookOfi {
            approximate: flow.approximate,
            normalized_numerator: flow.normalized_numerators[0].normalized().to_plain_string(),
            depth_denominator: flow.depth_denominator.normalized().to_plain_string(),
        }))
}

/// Evaluate one frozen decision on a paired replay from the verified archive reader.
/// BTC endpoints must be strictly before their window boundaries. OFI uses
/// the same interval and the last quote before its start as predecessor. At receipt
/// ties, OFI keeps every update in archive order and returns use the last quote.
/// The target uses as-of quotes at decision
/// and horizon and requires a fresh update after the decision.
///
/// # Errors
/// Returns an error for invalid parameters, mismatched requests, malformed receipt ordering, or invalid in-window best books.
pub fn evaluate_returns(
    declaration: &ReturnDeclaration,
    replay: &PairReplay,
) -> Result<ReturnReport, ReturnError> {
    let request = declaration.request;
    let decision = declaration.decision_ms;
    let windows = &declaration.lookbacks_ms;
    let width = *windows.last().ok_or(ReturnError::Declaration)?;
    let horizon = decision
        .checked_add(declaration.horizon_ms)
        .ok_or(ReturnError::Declaration)?;
    if declaration.horizon_ms == 0
        || request.start_ms >= decision
        || horizon > request.end_ms
        || request.max_quote_gap_ms == 0
        || request.max_source_age_ms == 0
        || windows.array_windows().any(|[first, next]| first >= next)
        || windows
            .iter()
            .any(|&width| !(1_000..=30_000).contains(&width) && width != 60_000)
    {
        return Err(ReturnError::Declaration);
    }
    Window::new(
        decision,
        width,
        declaration.delay_ms,
        declaration.measured_latency_ms,
    )
    .map_err(|_| ReturnError::Declaration)?;
    let cutoff = decision - declaration.delay_ms;
    if request != replay.request {
        return Err(ReturnError::Replay);
    }
    let quotes = replay.quotes.as_ref();
    if let Some(quotes) = quotes {
        for series in [&quotes.btc, &quotes.follower] {
            if series
                .iter()
                .any(|quote| !(request.start_ms..=request.end_ms).contains(&quote.receipt_ms))
                || series
                    .array_windows()
                    .any(|[first, next]| first.receipt_ms > next.receipt_ms)
            {
                return Err(ReturnError::Replay);
            }
        }
    }

    let zero = Dec::parse("0").map_err(|_| ReturnError::Declaration)?;
    let gap = request.max_quote_gap_ms;
    let trials = windows
        .iter()
        .map(|&lookback_ms| {
            let btc_return = quotes.and_then(|quotes| {
                let start = as_of(&quotes.btc, (cutoff - lookback_ms).checked_sub(1)?, gap)?;
                let end = as_of(&quotes.btc, cutoff - 1, gap)?;
                midpoint_return(start, end, &zero)
            });
            let btc_ofi = match quotes {
                Some(quotes) => delayed_ofi(&quotes.btc, declaration, cutoff, lookback_ms)?,
                None => None,
            };
            Ok(ReturnTrial {
                lookback_ms,
                btc_return,
                btc_ofi,
            })
        })
        .collect::<Result<Vec<_>, ReturnError>>()?;
    let target = quotes.and_then(|quotes| {
        let start = as_of(&quotes.follower, decision, gap)?;
        let end = as_of(&quotes.follower, horizon, gap)?;
        if end.receipt_ms <= decision {
            return None;
        }
        midpoint_return(start, end, &zero)
    });
    Ok(ReturnReport {
        declaration: declaration.clone(),
        archive: replay.archive.clone(),
        evidence_class: EvidenceClass::Exploratory,
        max_receipt_age_ms: quotes.map(|quotes| quotes.max_receipt_age_ms),
        max_clock_divergence_ms: quotes.map(|quotes| quotes.max_clock_divergence_ms),
        trials,
        target,
    })
}
