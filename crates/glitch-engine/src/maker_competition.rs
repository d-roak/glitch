//! Offline sensitivity for independent, predeclared resting-order episodes.

use std::{cmp::Ordering, collections::BTreeSet};

use glitch_canon::sha256_parts;
use glitch_num::{Dec, NumError};
use serde::{Deserialize, Serialize};

pub const ENGINE_ID: &str = "maker-competition-v1";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Study {
    pub model: Model,
    pub strategies: Vec<Strategy>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub seed: u64,
    pub intensity_bps: u32,
    pub arrival_rate_ppm_per_second: u32,
    pub competitor_lots: u64,
    pub require_positive_at_full_stress: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Strategy {
    pub id: String,
    pub quote_unit: String,
    pub opportunities: Vec<Opportunity>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Opportunity {
    pub id: String,
    pub rested_ms: u64,
    pub queue_ahead_lots: u64,
    pub aggressor_lots: u64,
    pub order_lots: u64,
    pub filled_episode_fills: u64,
    pub net_if_filled: String,
}

#[derive(Debug, Serialize)]
pub struct Report<'a> {
    pub engine_id: &'static str,
    pub model: &'a Model,
    pub live_eligible: bool,
    pub strategies: Vec<StrategyReport<'a>>,
}

#[derive(Debug, Serialize)]
pub struct StrategyReport<'a> {
    pub id: &'a str,
    pub quote_unit: &'a str,
    pub stress_gate_passed: Option<bool>,
    pub levels: [Level; 3],
}

#[derive(Debug, Serialize)]
pub struct Level {
    pub relative_intensity: &'static str,
    // Twice the effective bps, so half of an odd declared intensity stays exact.
    pub intensity_half_bps: u32,
    pub net_profit: String,
    pub fill_count: u64,
    pub blocked_loss_reserve: String,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "model requires intensity <= 10000 bps, arrival rate <= 1000000 ppm/s and positive competitor lots"
    )]
    Model,
    #[error(
        "at least one strategy is required with distinct nonblank IDs and explicit quote units"
    )]
    Strategy,
    #[error(
        "strategy {0}: opportunities require distinct nonblank IDs, positive resting time, order lots and fill counts"
    )]
    Opportunity(String),
    #[error("fill count overflow")]
    FillCount,
    #[error(transparent)]
    Decimal(#[from] NumError),
}

struct Totals {
    net_profit: Dec,
    reserve: Dec,
    fills: u64,
}

pub fn evaluate(study: &Study) -> Result<Report<'_>, Error> {
    let model = &study.model;
    if model.intensity_bps > 10_000
        || model.arrival_rate_ppm_per_second > 1_000_000
        || model.competitor_lots == 0
    {
        return Err(Error::Model);
    }

    let mut ids = BTreeSet::new();
    if study.strategies.is_empty()
        || study.strategies.iter().any(|strategy| {
            strategy.id.trim().is_empty()
                || strategy.quote_unit.trim().is_empty()
                || !ids.insert(&strategy.id)
        })
    {
        return Err(Error::Strategy);
    }

    let strategies = study
        .strategies
        .iter()
        .map(|strategy| evaluate_strategy(model, strategy))
        .collect::<Result<_, _>>()?;
    Ok(Report {
        engine_id: ENGINE_ID,
        model,
        live_eligible: false,
        strategies,
    })
}

fn evaluate_strategy<'a>(
    model: &Model,
    strategy: &'a Strategy,
) -> Result<StrategyReport<'a>, Error> {
    let zero = Dec::parse("0")?;
    let intensities = [0, model.intensity_bps, 2 * model.intensity_bps];
    let mut totals: [Totals; 3] = std::array::from_fn(|_| Totals {
        net_profit: zero,
        reserve: zero,
        fills: 0,
    });
    let mut opportunities: Vec<_> = strategy.opportunities.iter().collect();
    opportunities.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    let mut ids = BTreeSet::new();
    for opportunity in opportunities {
        if opportunity.id.trim().is_empty()
            || !ids.insert(&opportunity.id)
            || opportunity.rested_ms == 0
            || opportunity.order_lots == 0
            || opportunity.filled_episode_fills == 0
        {
            return Err(Error::Opportunity(strategy.id.clone()));
        }
        let net = Dec::parse(&opportunity.net_if_filled)?;
        let available = opportunity
            .aggressor_lots
            .saturating_sub(opportunity.queue_ahead_lots);
        let Some(spare_lots) = available.checked_sub(opportunity.order_lots) else {
            continue;
        };
        let draw = arrival_draw(model.seed, &strategy.id, &opportunity.id);
        for (total, intensity) in totals.iter_mut().zip(intensities) {
            let blocked = spare_lots < model.competitor_lots
                && competitor_arrives(model, opportunity.rested_ms, intensity, draw);
            if !blocked {
                total.fills = total
                    .fills
                    .checked_add(opportunity.filled_episode_fills)
                    .ok_or(Error::FillCount)?;
                total.net_profit = total.net_profit.checked_add(&net)?;
            } else if net.compare(&zero) == Ordering::Less {
                // Keep losses from blocked baseline fills in the conservative profit.
                total.reserve = total.reserve.checked_sub(&net)?;
                total.net_profit = total.net_profit.checked_add(&net)?;
            }
        }
    }

    let [base, half, full] = totals;
    let stress_gate_passed = model
        .require_positive_at_full_stress
        .then(|| full.net_profit.compare(&zero) == Ordering::Greater);
    Ok(StrategyReport {
        id: &strategy.id,
        quote_unit: &strategy.quote_unit,
        stress_gate_passed,
        levels: [
            base.level("0x", 0),
            half.level("0.5x", model.intensity_bps),
            full.level("1x", 2 * model.intensity_bps),
        ],
    })
}

impl Totals {
    fn level(self, relative_intensity: &'static str, intensity_half_bps: u32) -> Level {
        Level {
            relative_intensity,
            intensity_half_bps,
            net_profit: self.net_profit.to_canonical_string(),
            fill_count: self.fills,
            blocked_loss_reserve: self.reserve.to_canonical_string(),
        }
    }
}

#[expect(
    clippy::expect_used,
    reason = "SHA-256 hex always starts with eight hexadecimal digits"
)]
fn arrival_draw(seed: u64, strategy: &str, opportunity: &str) -> u32 {
    let hex = sha256_parts([
        ENGINE_ID.as_bytes(),
        &seed.to_be_bytes(),
        &(strategy.len() as u64).to_be_bytes(),
        strategy.as_bytes(),
        opportunity.as_bytes(),
    ]);
    hex.get(..8)
        .and_then(|prefix| u32::from_str_radix(prefix, 16).ok())
        .expect("valid SHA-256 prefix")
}

fn competitor_arrives(model: &Model, rested_ms: u64, intensity: u32, draw: u32) -> bool {
    // At most one arrival. Linear exposure, capped at probability one before
    // scaling by intensity. A shared draw gives nested arrivals at 0x/0.5x/1x.
    const PPM_MS: u128 = 1_000_000_000;
    const FULL_HALF_BPS: u128 = 20_000;
    let exposure =
        (u128::from(model.arrival_rate_ppm_per_second) * u128::from(rested_ms)).min(PPM_MS);
    u128::from(draw) * PPM_MS * FULL_HALF_BPS < (1_u128 << 32) * exposure * u128::from(intensity)
}
