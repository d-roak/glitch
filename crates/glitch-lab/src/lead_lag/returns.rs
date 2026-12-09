//! Receipt-delayed BTC midpoint returns and forward ETH/SOL quote targets.

use std::cmp::Ordering;

use glitch_data::{
    lead_lag::{PairReplay, PairRequest, Quote, VerifiedArchive},
    tick::order_flow::Window,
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

/// Evaluate one frozen decision on a paired replay from the verified archive reader.
/// BTC endpoints must be strictly before their window boundaries. At receipt
/// ties the last archived quote wins. The target uses as-of quotes at decision
/// and horizon and requires a fresh update after the decision.
///
/// # Errors
/// Returns an error for invalid parameters, mismatched requests, or malformed receipt ordering.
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
            ReturnTrial {
                lookback_ms,
                btc_return,
            }
        })
        .collect();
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
