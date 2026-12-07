//! Frozen, content-addressed study declarations.

use glitch_canon::{Jcs, Strict, sha256_hex};
use glitch_stats::validation::{self, Config, Interval, Plan};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub type Cell = BTreeMap<String, String>;

#[derive(Debug, thiserror::Error)]
pub enum StudyError {
    #[error(transparent)]
    Toml(#[from] toml::de::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Encoding(#[from] glitch_canon::EncodeError),
    #[error("declared {declared} trials but the grid yields {actual}")]
    TrialCount { declared: u32, actual: u32 },
    #[error("expected nonblank distinct values in {0}")]
    InvalidValues(String),
    #[error("duplicate trial cell or supplemental cell with different axes")]
    InvalidSupplement,
    #[error("a declaration may contain at most 100,000 trial cells")]
    GridTooLarge,
    #[error("accounting is deterministic and cannot declare challengers or guards")]
    AccountingAlternatives,
    #[error("unsupported study declaration version {0}")]
    Version(u8),
    #[error("the label_intervals splitter requires a validation configuration")]
    MissingValidation,
    #[error("validation configuration requires the label_intervals splitter")]
    UnexpectedValidation,
    #[error(transparent)]
    Validation(#[from] validation::Error),
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    #[serde(default = "version")]
    version: u8,
    id: String,
    declared_trials: u32,
    inherited_trials: Option<u32>,
    splitter: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    validation: Option<Config>,
    cost_cases: Vec<String>,
    delays: Vec<String>,
    controls: Vec<String>,
    thresholds: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gate: Option<crate::gate::Declaration>,
    grid: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    supplemental: Vec<Cell>,
    layers: BTreeMap<Layer, Techniques>,
}

fn version() -> u8 {
    1
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
enum Layer {
    Accounting,
    Data,
    Probability,
    Filter,
    Sizing,
    Execution,
    Risk,
    Evaluation,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Techniques {
    primary: Option<String>,
    challengers: Vec<String>,
    guards: Vec<String>,
}

/// The authored plan has no mutable accessors. Any revision produces new bytes and a new digest.
#[derive(Debug)]
pub struct StudyDeclaration {
    fields: Fields,
    cells: Vec<Cell>,
    canonical: String,
    digest: String,
}

impl StudyDeclaration {
    pub fn from_toml(input: &str) -> Result<Self, StudyError> {
        Self::freeze(toml::from_str(input)?)
    }

    pub fn from_json(input: &[u8]) -> Result<Self, StudyError> {
        Self::freeze(Strict::decode(input)?)
    }

    fn freeze(fields: Fields) -> Result<Self, StudyError> {
        if fields.version != version() {
            return Err(StudyError::Version(fields.version));
        }
        validate_values("id", [&fields.id])?;
        validate_values("splitter", [&fields.splitter])?;
        match (fields.splitter.as_str(), fields.validation) {
            ("label_intervals", Some(config)) => config.validate()?,
            ("label_intervals", None) => return Err(StudyError::MissingValidation),
            (_, Some(_)) => return Err(StudyError::UnexpectedValidation),
            (_, None) => {}
        }
        if fields.cost_cases.is_empty() || fields.thresholds.is_empty() || fields.grid.is_empty() {
            return Err(StudyError::InvalidValues(
                "cost_cases, thresholds or grid".into(),
            ));
        }
        validate_values("cost_cases", &fields.cost_cases)?;
        validate_values("delays", &fields.delays)?;
        validate_values("controls", &fields.controls)?;
        for (name, value) in &fields.thresholds {
            validate_values("threshold key", [name])?;
            validate_values(name, [value])?;
        }
        for (layer, techniques) in &fields.layers {
            if *layer == Layer::Accounting
                && (!techniques.challengers.is_empty() || !techniques.guards.is_empty())
            {
                return Err(StudyError::AccountingAlternatives);
            }
            validate_values(
                &format!("{layer:?} techniques"),
                techniques
                    .primary
                    .iter()
                    .chain(&techniques.challengers)
                    .chain(&techniques.guards),
            )?;
        }
        let count = fields
            .grid
            .iter()
            .try_fold(1_usize, |count, (name, values)| {
                validate_values("axis name", [name])?;
                validate_values(name, values)?;
                if values.is_empty() {
                    return Err(StudyError::InvalidValues(name.clone()));
                }
                count
                    .checked_mul(values.len())
                    .filter(|n| *n <= 100_000)
                    .ok_or(StudyError::GridTooLarge)
            })?;
        let actual = count
            .checked_add(fields.supplemental.len())
            .filter(|n| *n <= 100_000)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or(StudyError::GridTooLarge)?;
        if actual != fields.declared_trials {
            return Err(StudyError::TrialCount {
                declared: fields.declared_trials,
                actual,
            });
        }
        let mut cells = vec![Cell::new()];
        for (axis, values) in &fields.grid {
            cells = cells
                .into_iter()
                .flat_map(|cell| {
                    values.iter().map(move |value| {
                        let mut cell = cell.clone();
                        cell.insert(axis.clone(), value.clone());
                        cell
                    })
                })
                .collect();
        }
        let mut unique: BTreeSet<_> = cells.into_iter().collect();
        for cell in &fields.supplemental {
            if !cell.keys().eq(fields.grid.keys()) || !unique.insert(cell.clone()) {
                return Err(StudyError::InvalidSupplement);
            }
            for value in cell.values() {
                validate_values("supplemental value", [value])?;
            }
        }
        let canonical = canonical_json(&fields)?;
        let digest = sha256_hex(canonical.as_bytes());
        Ok(Self {
            fields,
            cells: unique.into_iter().collect(),
            canonical,
            digest,
        })
    }

    /// Produce the research split plan using the configuration frozen in this declaration.
    pub fn validation_plan(&self, labels: &[Interval]) -> Result<Plan, StudyError> {
        let config = self
            .fields
            .validation
            .ok_or(StudyError::MissingValidation)?;
        Ok(validation::plan(config, labels)?)
    }

    pub(crate) fn validation_config(&self) -> Option<Config> {
        self.fields.validation
    }

    pub(crate) fn gate(&self) -> Option<&crate::gate::Declaration> {
        self.fields.gate.as_ref()
    }

    pub(crate) fn thresholds(&self) -> &BTreeMap<String, String> {
        &self.fields.thresholds
    }

    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    pub fn declared_trial_count(&self) -> u32 {
        self.fields.declared_trials
    }

    pub fn inherited_trial_count(&self) -> Option<u32> {
        self.fields.inherited_trials
    }

    pub fn canonical_json(&self) -> &str {
        &self.canonical
    }

    pub fn sha256(&self) -> &str {
        &self.digest
    }
}

fn validate_values<'a>(
    field: &str,
    values: impl IntoIterator<Item = &'a String>,
) -> Result<(), StudyError> {
    let mut seen = BTreeSet::new();
    if values
        .into_iter()
        .any(|value| value.trim().is_empty() || !seen.insert(value))
    {
        return Err(StudyError::InvalidValues(field.to_owned()));
    }
    Ok(())
}

pub(crate) fn canonical_json(value: &impl Serialize) -> Result<String, StudyError> {
    Ok(Jcs::encode(&Strict::value(&serde_json::to_vec(value)?)?)?)
}
