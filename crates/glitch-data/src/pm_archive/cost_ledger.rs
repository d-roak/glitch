//! Strict, replayable cost ledgers for one contract in a pinned local archive.

use super::{Archive, Error, RegimeTag, Result, decimal, market, require};
use glitch_canon::{DecimalString, Strict, sha256_hex};
use glitch_polymarket::{COST_GRID_ENGINE_ID, CostGrid, CostRole, Decimal, Market};
use serde::{Deserialize, Serialize};

const SCHEMA_VERSION: u8 = 1;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Declaration {
    schema_version: u8,
    archive_manifest_sha256: String,
    condition_id: String,
    regime: String,
    expiries_ms: Vec<u64>,
    half_spread: DecimalString,
    buffer: DecimalString,
    role: Role,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Role {
    Taker {},
    MakerAssumption {
        fee_per_share: DecimalString,
        adverse_selection: DecimalString,
    },
}

/// A grid whose exact declaration bytes and archive manifest are pinned before evaluation.
pub struct CostStudy {
    declaration: Declaration,
    declaration_sha256: String,
    market: Market,
    half_spread: Decimal,
    buffer: Decimal,
    role: CostRole,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CostLedger {
    schema_version: u8,
    engine_id: String,
    archive_manifest_sha256: String,
    declaration_sha256: String,
    condition_id: String,
    regime: String,
    role: String,
    live_eligible: bool,
    rows: Vec<LedgerRow>,
}

impl CostLedger {
    pub fn engine_id(&self) -> &str {
        &self.engine_id
    }

    pub fn regime(&self) -> &str {
        &self.regime
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LedgerRow {
    expiry_ms: u64,
    price: String,
    outcome: Outcome,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
enum Outcome {
    Calculated {
        fee_per_share: String,
        minimum_calibration_edge: String,
        break_even: String,
        positive_edge_possible: bool,
    },
    Failed {
        reason: String,
    },
}

/// A decile view of the same single-condition grid as the full ledger.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CostSummary {
    schema_version: u8,
    engine_id: String,
    archive_manifest_sha256: String,
    declaration_sha256: String,
    condition_id: String,
    regime: String,
    role: String,
    live_eligible: bool,
    bands: Vec<PriceBand>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PriceBand {
    expiry_ms: u64,
    price_from: String,
    price_to_exclusive: String,
    ticks: usize,
    failed_ticks: usize,
    impossible_ticks: usize,
    break_even: Option<Range<String>>,
    minimum_calibration_edge: Option<Range<String>>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Range<T> {
    min: T,
    max: T,
}

impl Range<Decimal> {
    fn include(range: &mut Option<Self>, value: Decimal) {
        let range = range.get_or_insert(Self {
            min: value,
            max: value,
        });
        if value < range.min {
            range.min = value;
        }
        if value > range.max {
            range.max = value;
        }
    }

    fn into_strings(self) -> Range<String> {
        Range {
            min: self.min.to_string(),
            max: self.max.to_string(),
        }
    }
}

impl CostStudy {
    pub fn from_json(archive: &Archive, bytes: &[u8], declaration_sha256: &str) -> Result<Self> {
        if sha256_hex(bytes) != declaration_sha256 {
            return Err(Error::Integrity("cost declaration"));
        }
        let declaration: Declaration = Strict::decode(bytes).map_err(Error::Json)?;
        require(
            declaration.schema_version == SCHEMA_VERSION
                && declaration.archive_manifest_sha256 == archive.manifest_sha256(),
            "cost declaration version or archive manifest hash",
        )?;
        let contract = archive
            .records()
            .contracts
            .iter()
            .find(|record| record.condition_id == declaration.condition_id)
            .ok_or(Error::Invalid(
                "cost declaration condition is absent from archive",
            ))?;
        require(
            contract.regime == declaration.regime,
            "cost declaration regime disagrees with archived contract",
        )?;
        let regime = archive
            .provenance()
            .regimes
            .iter()
            .find(|regime| regime.id == contract.regime)
            .ok_or(Error::Invalid(
                "cost declaration regime has no archive evidence",
            ))?;
        let market = market(contract, regime)?;
        let half_spread = decimal(&declaration.half_spread)?;
        let buffer = decimal(&declaration.buffer)?;
        let role = match &declaration.role {
            Role::Taker {} => CostRole::Taker,
            Role::MakerAssumption {
                fee_per_share,
                adverse_selection,
            } => {
                let RegimeTag::Documented(tag) = &regime.tag else {
                    return Err(Error::Invalid(
                        "maker fees require documented regime evidence",
                    ));
                };
                let fee_per_share = decimal(fee_per_share)?;
                require(
                    decimal(&tag.maker_fee_rate)?.is_zero() && fee_per_share.is_zero(),
                    "maker cost ledgers require a documented zero fee and explicit zero fee per share",
                )?;
                CostRole::MakerAssumption {
                    fee_per_share,
                    adverse_selection: decimal(adverse_selection)?,
                }
            }
        };
        let study = Self {
            declaration,
            declaration_sha256: declaration_sha256.to_owned(),
            market,
            half_spread,
            buffer,
            role,
        };
        study.grid()?;
        Ok(study)
    }

    fn grid(&self) -> Result<CostGrid<'_>> {
        CostGrid::new(
            &self.market,
            &self.declaration.regime,
            self.declaration.expiries_ms.clone(),
            self.half_spread,
            self.buffer,
            self.role,
        )
        .map_err(Error::Market)
    }

    /// Keep every expiry/tick and its outcome, including arithmetic failures.
    pub fn evaluate(&self) -> Result<CostLedger> {
        let grid = self.grid()?.evaluate();
        let rows = grid
            .rows
            .into_iter()
            .map(|row| LedgerRow {
                expiry_ms: row.expiry_ms,
                price: row.price.to_string(),
                outcome: match row.outcome {
                    Ok(metrics) => Outcome::Calculated {
                        fee_per_share: metrics.fee_per_share.to_string(),
                        minimum_calibration_edge: metrics.minimum_calibration_edge.to_string(),
                        break_even: metrics.break_even.to_string(),
                        positive_edge_possible: metrics.positive_edge_possible,
                    },
                    Err(error) => Outcome::Failed {
                        reason: error.to_string(),
                    },
                },
            })
            .collect();
        Ok(CostLedger {
            schema_version: SCHEMA_VERSION,
            engine_id: COST_GRID_ENGINE_ID.to_owned(),
            archive_manifest_sha256: self.declaration.archive_manifest_sha256.clone(),
            declaration_sha256: self.declaration_sha256.clone(),
            condition_id: self.declaration.condition_id.clone(),
            regime: self.declaration.regime.clone(),
            role: self.role.label().to_owned(),
            live_eligible: false,
            rows,
        })
    }

    /// Summarize each expiry with fixed, lower-inclusive price deciles.
    /// Failed ticks count toward coverage and contribute no metrics.
    pub fn summarize(&self) -> Result<CostSummary> {
        const BOUNDARIES: [&str; 11] = [
            "0", "0.1", "0.2", "0.3", "0.4", "0.5", "0.6", "0.7", "0.8", "0.9", "1",
        ];
        let grid = self.grid()?.evaluate();
        let mut rows = grid.rows.into_iter().peekable();
        let mut bands = Vec::new();
        for &expiry_ms in &self.declaration.expiries_ms {
            for (from, to) in BOUNDARIES.into_iter().zip(BOUNDARIES.into_iter().skip(1)) {
                let upper: Decimal = to.parse().map_err(|_| Error::Invalid("decile boundary"))?;
                let mut band = PriceBand {
                    expiry_ms,
                    price_from: from.to_owned(),
                    price_to_exclusive: to.to_owned(),
                    ticks: 0,
                    failed_ticks: 0,
                    impossible_ticks: 0,
                    break_even: None,
                    minimum_calibration_edge: None,
                };
                let mut break_even = None;
                let mut calibration = None;
                while let Some(row) =
                    rows.next_if(|row| row.expiry_ms == expiry_ms && row.price < upper)
                {
                    band.ticks += 1;
                    match row.outcome {
                        Ok(metrics) => {
                            Range::include(&mut break_even, metrics.break_even);
                            Range::include(&mut calibration, metrics.minimum_calibration_edge);
                            band.impossible_ticks += usize::from(!metrics.positive_edge_possible);
                        }
                        Err(_) => band.failed_ticks += 1,
                    }
                }
                band.break_even = break_even.map(Range::into_strings);
                band.minimum_calibration_edge = calibration.map(Range::into_strings);
                bands.push(band);
            }
        }
        Ok(CostSummary {
            schema_version: SCHEMA_VERSION,
            engine_id: COST_GRID_ENGINE_ID.to_owned(),
            archive_manifest_sha256: self.declaration.archive_manifest_sha256.clone(),
            declaration_sha256: self.declaration_sha256.clone(),
            condition_id: self.declaration.condition_id.clone(),
            regime: self.declaration.regime.clone(),
            role: self.role.label().to_owned(),
            live_eligible: false,
            bands,
        })
    }

    /// Reject unknown fields and verify every band against the pinned declaration.
    pub fn verify_summary(&self, bytes: &[u8]) -> Result<()> {
        let summary: CostSummary = Strict::decode(bytes).map_err(Error::Json)?;
        require(
            summary == self.summarize()?,
            "cost summary disagrees with replay",
        )
    }

    /// Reject schema violations or any discrepancy with a fresh deterministic evaluation.
    pub fn verify_report(&self, bytes: &[u8]) -> Result<()> {
        let ledger: CostLedger = Strict::decode(bytes).map_err(Error::Json)?;
        require(
            ledger == self.evaluate()?,
            "cost report disagrees with replay",
        )
    }
}
