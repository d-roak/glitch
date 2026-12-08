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

    /// Reject schema violations or any discrepancy with a fresh deterministic evaluation.
    pub fn verify_report(&self, bytes: &[u8]) -> Result<()> {
        let ledger: CostLedger = Strict::decode(bytes).map_err(Error::Json)?;
        require(
            ledger == self.evaluate()?,
            "cost report disagrees with replay",
        )
    }
}
