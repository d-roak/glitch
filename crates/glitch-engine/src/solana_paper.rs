//! Single-leg offline fill model for verified constant-product pools.

use std::cmp::Ordering;

use glitch_num::{Dec, NumError, RoundingMode};

pub const ENGINE_ID: &str = "solana-constant-product-paper-v1";
pub const LIVE_EXECUTION_ELIGIBLE: bool = false;

#[derive(Clone, Copy, Debug)]
pub struct Costs {
    /// Fraction of gross input, charged in the input asset.
    pub dex_fee: Dec,
    /// Fixed charges are denominated in the pool quote asset.
    pub network_fee: Dec,
    pub priority_fee: Dec,
    pub tip: Dec,
    /// Maximum loss of output relative to the fee-adjusted spot quote.
    pub slippage_cap: Dec,
    pub quote_decimals: u8,
    pub base_decimals: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct Reserves {
    pub observed_ms: u64,
    pub base: Dec,
    pub quote: Dec,
}

#[derive(Clone, Copy, Debug)]
pub struct ReserveObservation {
    pub available_ms: u64,
    /// An archive gap or unverifiable observation is represented by None.
    pub reserves: Option<Reserves>,
}

#[derive(Clone, Copy, Debug)]
pub enum Side {
    Buy,
    Sell,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reject {
    NoObservation,
    MissingReserves,
    StaleReserves,
    NoLiquidity,
    Dust,
    SlippageCap,
}

#[derive(Debug)]
pub struct Fill {
    pub available_ms: u64,
    pub observed_ms: u64,
    pub side: Side,
    pub gross_input: Dec,
    pub dex_fee: Dec,
    pub output: Dec,
    pub network_fee: Dec,
    pub priority_fee: Dec,
    pub tip: Dec,
    pub quote_cash_change: Dec,
}

#[derive(Debug)]
pub enum Outcome {
    Filled(Box<Fill>),
    Rejected {
        reason: Reject,
        available_ms: Option<u64>,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid paper fill declaration or reserve tape")]
    InvalidInput,
    #[error(transparent)]
    Numeric(#[from] NumError),
}

fn aligned(value: Dec, scale: i32, zero: Dec) -> Result<bool, NumError> {
    Ok(value.compare(&zero) != Ordering::Less
        && value.quantize(scale, RoundingMode::Floor)?.compare(&value) == Ordering::Equal)
}

/// Evaluate one simulated action on one pool's tape. The caller must bind the
/// tape to the pool and verify its invariant, reserve provenance and quote
/// denomination. The first receipt in the fill window decides the outcome.
/// The source observation must also be at or after the scheduled fill time.
///
/// The caller owns exposure, cash and inventory checks across actions. This
/// function is a counterfactual fill calculation and does not mutate the tape.
pub fn evaluate_fill(
    tape: &[ReserveObservation],
    decision_ms: u64,
    delay_ms: u64,
    max_wait_ms: u64,
    side: Side,
    gross_input: Dec,
    costs: Costs,
) -> Result<Outcome, Error> {
    let zero = Dec::parse("0")?;
    let one = Dec::parse("1")?;
    let quote_scale = -i32::from(costs.quote_decimals);
    let base_scale = -i32::from(costs.base_decimals);
    let (input_scale, output_scale) = match side {
        Side::Buy => (quote_scale, base_scale),
        Side::Sell => (base_scale, quote_scale),
    };
    if costs.quote_decimals > 18
        || costs.base_decimals > 18
        || gross_input.compare(&zero) != Ordering::Greater
        || !aligned(gross_input, input_scale, zero)?
        || costs.dex_fee.compare(&one) != Ordering::Less
        || costs.slippage_cap.compare(&one) != Ordering::Less
        || !aligned(costs.dex_fee, -18, zero)?
        || !aligned(costs.slippage_cap, -18, zero)?
        || !aligned(costs.network_fee, quote_scale, zero)?
        || !aligned(costs.priority_fee, quote_scale, zero)?
        || !aligned(costs.tip, quote_scale, zero)?
        || tape
            .windows(2)
            .any(|pair| matches!(pair, [a, b] if a.available_ms >= b.available_ms))
    {
        return Err(Error::InvalidInput);
    }

    let due = decision_ms
        .checked_add(delay_ms)
        .ok_or(Error::InvalidInput)?;
    let deadline = due.checked_add(max_wait_ms).ok_or(Error::InvalidInput)?;
    let index = tape.partition_point(|observation| observation.available_ms < due);
    let Some(observation) = tape.get(index).filter(|obs| obs.available_ms <= deadline) else {
        return Ok(Outcome::Rejected {
            reason: Reject::NoObservation,
            available_ms: None,
        });
    };
    let reject = |reason| {
        Ok(Outcome::Rejected {
            reason,
            available_ms: Some(observation.available_ms),
        })
    };
    let Some(reserves) = observation.reserves else {
        return reject(Reject::MissingReserves);
    };
    if reserves.observed_ms > observation.available_ms
        || !aligned(reserves.base, base_scale, zero)?
        || !aligned(reserves.quote, quote_scale, zero)?
    {
        return Err(Error::InvalidInput);
    }
    if reserves.observed_ms < due {
        return reject(Reject::StaleReserves);
    }
    if reserves.base.compare(&zero) == Ordering::Equal
        || reserves.quote.compare(&zero) == Ordering::Equal
    {
        return reject(Reject::NoLiquidity);
    }

    let (reserve_in, reserve_out) = match side {
        Side::Buy => (reserves.quote, reserves.base),
        Side::Sell => (reserves.base, reserves.quote),
    };
    let dex_fee = gross_input.mul_round(&costs.dex_fee, input_scale, RoundingMode::Ceiling)?;
    let net_input = gross_input.checked_sub(&dex_fee)?;
    let product_scale = input_scale + output_scale;
    let numerator = reserve_out.mul_round(&net_input, product_scale, RoundingMode::Floor)?;
    let output = numerator.div_round(
        &reserve_in.checked_add(&net_input)?,
        output_scale,
        RoundingMode::Floor,
    )?;
    if output.compare(&zero) != Ordering::Greater {
        return reject(Reject::Dust);
    }
    // output >= (1 - cap) * reserve_out * net_input / reserve_in.
    // Quantums cover the full product so the comparison uses exact decimals.
    let minimum = numerator.mul_round(
        &one.checked_sub(&costs.slippage_cap)?,
        product_scale - 18,
        RoundingMode::Ceiling,
    )?;
    let actual = output.mul_round(&reserve_in, product_scale, RoundingMode::Floor)?;
    if actual.compare(&minimum) == Ordering::Less {
        return reject(Reject::SlippageCap);
    }

    let fixed = costs
        .network_fee
        .checked_add(&costs.priority_fee)?
        .checked_add(&costs.tip)?;
    let quote_cash_change = match side {
        Side::Buy => zero.checked_sub(&gross_input)?.checked_sub(&fixed)?,
        Side::Sell => output.checked_sub(&fixed)?,
    };
    Ok(Outcome::Filled(Box::new(Fill {
        available_ms: observation.available_ms,
        observed_ms: reserves.observed_ms,
        side,
        gross_input,
        dex_fee,
        output,
        network_fee: costs.network_fee,
        priority_fee: costs.priority_fee,
        tip: costs.tip,
        quote_cash_change,
    })))
}
