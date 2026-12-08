//! Offline validation of a frozen, fixed-size, one-bar strategy archive.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)] // Statistics only.

use std::{fs, path::Path};

use glitch_canon::{Strict, sha256_hex};
use glitch_num::Dec;
use glitch_stats::{SharpeSample, deflation_benchmark, validation::Interval};
use glitch_store::{ArtifactStore, Registry};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{
    evidence::{EvidenceError, InspectionLedger, Window, append_gate, reserve_gate},
    study::StudyDeclaration,
};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Declaration {
    author: String,
    pub(crate) proposer_model: String,
    pub(crate) knowledge_cutoff: u64,
    source: String,
    first_open_ms: u64,
    bar_ms: u64,
    bars: u32,
    development_sha256: String,
    holdout_sha256: String,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "expected a single-cell gate declaration with the seven fixed gate thresholds, valid proposer metadata, coverage and archive hashes"
    )]
    Declaration,
    #[error(transparent)]
    Evidence(#[from] EvidenceError),
    #[error(transparent)]
    Storage(#[from] glitch_store::Error),
}

const THRESHOLDS: [(&str, &str); 9] = [
    ("signal_shift_bars", "1"),
    ("round_trips", "100"),
    ("cost_multiplier", "2"),
    ("holdout_percent", "30"),
    ("holdout_sharpe", "0.5"),
    ("walk_forward_windows", "6"),
    ("profitable_windows", "5"),
    ("t_statistic", "3.0"),
    ("deflated_sharpe", "0.95"),
];

fn declaration(study: &StudyDeclaration) -> Result<&Declaration, Error> {
    let gate = study.gate().ok_or(Error::Declaration)?;
    let validation = study.validation_config().ok_or(Error::Declaration)?;
    let horizon = gate.bar_ms.checked_mul(3).ok_or(Error::Declaration)?;
    if study.declared_trial_count() != 1
        || validation
            .groups
            .checked_sub(validation.initial_train_groups)
            != Some(6)
        || validation.test_groups != 1
        || validation.max_label_horizon_ms < horizon
        || study.inherited_trial_count().unwrap_or_default() != 0
        || study.thresholds().len() != THRESHOLDS.len()
        || THRESHOLDS
            .iter()
            .any(|(name, value)| study.thresholds().get(*name).map(String::as_str) != Some(*value))
        || gate.author.trim().is_empty()
        || gate.author.trim() != gate.author
        || !gate.has_valid_proposer()
        || gate.bars < 20
        || [&gate.development_sha256, &gate.holdout_sha256]
            .iter()
            .any(|digest| {
                digest.len() != 64
                    || !digest
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            })
    {
        return Err(Error::Declaration);
    }
    Ok(gate)
}

impl Declaration {
    pub(crate) fn has_valid_proposer(&self) -> bool {
        !self.proposer_model.trim().is_empty()
            && self.proposer_model.trim() == self.proposer_model
            && (1..(1 << 53)).contains(&self.knowledge_cutoff)
    }

    fn development_bars(&self) -> u64 {
        let bars = u64::from(self.bars);
        bars - (bars * 30).div_ceil(100)
    }

    fn time(&self, bar: u64) -> Result<u64, Error> {
        self.bar_ms
            .checked_mul(bar)
            .and_then(|offset| self.first_open_ms.checked_add(offset))
            .ok_or(Error::Declaration)
    }

    fn windows(&self) -> Result<(Window, Window), Error> {
        let cut = self.time(self.development_bars())?;
        Ok((
            Window::new(&self.source, self.first_open_ms, cut)?,
            Window::new(&self.source, cut, self.time(u64::from(self.bars))?)?,
        ))
    }
}

pub fn holdout_window(study: &StudyDeclaration) -> Result<Window, Error> {
    Ok(declaration(study)?.windows()?.1)
}

/// Persist the declaration before evaluation. The evaluation loads only
/// archives whose exact byte identities are committed in this declaration.
pub fn freeze(study: &StudyDeclaration, artifacts: &ArtifactStore) -> Result<String, Error> {
    holdout_window(study)?;
    Ok(artifacts.put(study.canonical_json().as_bytes())?)
}

pub fn run(
    study: &StudyDeclaration,
    artifacts: &ArtifactStore,
    registry_path: &Path,
    development_path: &Path,
    holdout_path: &Path,
    at_ms: i64,
) -> Result<Value, Error> {
    let declaration = declaration(study)?;
    let (development_window, holdout_window) = declaration.windows()?;
    artifacts.get(study.sha256())?;
    let mut inspection = InspectionLedger::open(registry_path, "")?;
    let mut registry = Registry::open_rw(registry_path)?;
    let n = reserve_gate(&mut registry, study.sha256(), at_ms)?;
    let development = inspection
        .read_development(&development_window, at_ms)
        .map_err(|_| "development_access_denied")
        .and_then(|()| {
            load(
                development_path,
                &declaration.development_sha256,
                declaration.development_bars(),
            )
        });
    let holdout = if development.is_ok() {
        inspection
            .read_holdout(&holdout_window, at_ms)
            .map_err(|_| "holdout_access_denied")
            .and_then(|()| {
                load(
                    holdout_path,
                    &declaration.holdout_sha256,
                    u64::from(declaration.bars) - declaration.development_bars(),
                )
            })
    } else {
        Err("development_unavailable")
    };
    let baseline = gates(study, declaration, &development, &holdout, n, false);
    let shifted = gates(study, declaration, &development, &holdout, n, true);
    let passed = |gates: &Map<String, Value>| {
        !gates.is_empty()
            && gates
                .values()
                .all(|gate| gate.get("status").and_then(Value::as_str) == Some("PASS"))
    };
    let shifted_passes = passed(&shifted);
    let contaminated =
        |gates: &Map<String, Value>| gates.values().any(|gate| gate["status"] == "CONTAMINATED");
    let shifted_status = verdict_status(shifted_passes, contaminated(&shifted));
    let contamination = contaminated(&baseline) || contaminated(&shifted);
    let passes = shifted_passes && passed(&baseline);
    let mut gates = baseline;
    gates.insert(
        "look_ahead".into(),
        json!({
            "value": shifted_passes,
            "threshold": {"shift_bars": 1, "fill": "next_open", "required": "PASS"},
            "status": shifted_status,
            "shifted_gates": shifted
        }),
    );
    let inputs = json!({
        "declaration_sha256": study.sha256(),
        "development_sha256": declaration.development_sha256,
        "holdout_sha256": declaration.holdout_sha256
    });
    let verdict = json!({
        "version": 1,
        "status": verdict_status(passes, contamination),
        "author": declaration.author,
        "proposer_model": declaration.proposer_model,
        "knowledge_cutoff": declaration.knowledge_cutoff,
        "inputs_sha256": sha256_hex(inputs.to_string().as_bytes()),
        "inputs": inputs,
        "n_trials_to_date": n,
        "live_eligible": false,
        "gates": gates,
    });
    append_gate(&registry, study.sha256(), at_ms, verdict.clone())?;
    Ok(verdict)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bar {
    open: String,
    signal: i8,
    fees: String,
    slippage: String,
    #[serde(deserialize_with = "Option::deserialize")]
    trade: Option<Trade>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trade {
    side: i8,
    net_return: String,
}

struct Period {
    traded: bool,
    net: Dec,
    stressed: Dec,
}

struct Replay {
    baseline: Vec<Period>,
    shifted: Vec<Period>,
}

fn load(path: &Path, digest: &str, bars: u64) -> Result<Replay, &'static str> {
    let bytes = fs::read(path).map_err(|_| "archive_unavailable")?;
    if sha256_hex(&bytes) != digest {
        return Err("archive_hash_mismatch");
    }
    let rows: Vec<Bar> = Strict::decode(&bytes).map_err(|_| "invalid_archive_json")?;
    if u64::try_from(rows.len()).ok() != Some(bars) {
        return Err("invalid_archive_length");
    }
    replay(&rows).ok_or("invalid_archive_accounting")
}

fn replay(rows: &[Bar]) -> Option<Replay> {
    let zero = Dec::parse("0").ok()?;
    let parsed = rows
        .iter()
        .map(|row| {
            let open = Dec::parse(&row.open).ok()?;
            let fees = Dec::parse(&row.fees).ok()?;
            let slippage = Dec::parse(&row.slippage).ok()?;
            if !(-1..=1).contains(&row.signal)
                || !open.compare(&zero).is_gt()
                || fees.compare(&zero).is_lt()
                || slippage.compare(&zero).is_lt()
            {
                return None;
            }
            Some((open, fees.checked_add(&slippage).ok()?))
        })
        .collect::<Option<Vec<_>>>()?;
    if rows.first()?.trade.is_some() || rows.last()?.trade.is_some() {
        return None;
    }
    let mut baseline = Vec::new();
    let mut shifted = Vec::new();
    let mut delayed_signal = 0;
    for ([signal, entry, _], [(open, cost), (close, _)]) in rows
        .array_windows::<3>()
        .zip(parsed.get(1..)?.array_windows::<2>())
    {
        let price_change = close.checked_sub(open).ok()?;
        let period = |side| {
            if side == 0 {
                return Some(Period {
                    traded: false,
                    net: zero,
                    stressed: zero,
                });
            }
            let gross = if side == 1 {
                price_change
            } else {
                zero.checked_sub(&price_change).ok()?
            };
            let net = gross.checked_sub(cost).ok()?;
            Some(Period {
                traded: true,
                net,
                stressed: net.checked_sub(cost).ok()?,
            })
        };
        let observed = period(signal.signal)?;
        match (&entry.trade, observed.traded) {
            (Some(trade), true)
                if trade.side == signal.signal
                    && Dec::parse(&trade.net_return)
                        .ok()?
                        .compare(&observed.net)
                        .is_eq() => {}
            (None, false) => {}
            _ => return None,
        }
        baseline.push(observed);
        shifted.push(period(delayed_signal)?);
        delayed_signal = signal.signal;
    }
    Some(Replay { baseline, shifted })
}

fn number(value: Dec) -> Option<f64> {
    let result: f64 = value.to_canonical_string().parse().ok()?;
    let round_trip = Dec::parse(&format!("{result:e}")).ok()?;
    (result.is_finite() && value.compare(&round_trip).is_eq()).then_some(result)
}

fn sample(periods: &[Period]) -> Option<SharpeSample> {
    let returns = periods
        .iter()
        .map(|p| number(p.net))
        .collect::<Option<Vec<_>>>()?;
    SharpeSample::from_returns(&returns)
}

fn total(mut values: impl Iterator<Item = Dec>) -> Option<Dec> {
    values.try_fold(Dec::parse("0").ok()?, |sum, value| {
        sum.checked_add(&value).ok()
    })
}

#[derive(Clone, Copy)]
struct WalkForwardWindow {
    start_ms: u64,
    profitable: Option<bool>,
}

fn windows(
    study: &StudyDeclaration,
    declaration: &Declaration,
    periods: &[Period],
) -> Option<[WalkForwardWindow; 6]> {
    let labels = (1..=u64::try_from(periods.len()).ok()?)
        .map(|bar| {
            Some(Interval {
                start_ms: declaration.time(bar.saturating_sub(2)).ok()?,
                end_ms: declaration.time(bar + 1).ok()?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let plan = study.validation_plan(&labels).ok()?;
    let zero = Dec::parse("0").ok()?;
    plan.walk_forward
        .iter()
        .map(|split| {
            let [block] = split.test.as_slice() else {
                return None;
            };
            let profitable = if split.train.is_empty() {
                None
            } else {
                total(periods.get(block.rows.clone())?.iter().map(|p| p.net))
                    .map(|net| net.compare(&zero).is_gt())
            };
            Some(WalkForwardWindow {
                start_ms: labels.get(block.rows.start)?.start_ms,
                profitable,
            })
        })
        .collect::<Option<Vec<_>>>()?
        .try_into()
        .ok()
}

fn verdict_status(pass: bool, contaminated: bool) -> &'static str {
    if contaminated {
        "CONTAMINATED"
    } else if pass {
        "PASS"
    } else {
        "FAIL"
    }
}

fn flag_contamination(gate: &mut Map<String, Value>, contaminated: bool) {
    if contaminated {
        gate.insert("status".into(), json!("CONTAMINATED"));
        if let Some(reason) = gate.insert(
            "reason".into(),
            json!("Evaluation starts before the proposer knowledge cutoff"),
        ) && !reason.is_null()
        {
            gate.insert("unavailable_reason".into(), reason);
        }
    }
}

fn gate_value<T: Serialize>(
    value: Option<T>,
    threshold: Value,
    passes: impl FnOnce(&T) -> bool,
    reason: &str,
) -> Map<String, Value> {
    let pass = value.as_ref().is_some_and(passes);
    let unavailable = value.is_none();
    Map::from_iter([
        ("value".into(), json!(value)),
        ("threshold".into(), threshold),
        ("status".into(), json!(verdict_status(pass, false))),
        ("reason".into(), json!(unavailable.then_some(reason))),
    ])
}

fn gates(
    study: &StudyDeclaration,
    declaration: &Declaration,
    development: &Result<Replay, &'static str>,
    holdout: &Result<Replay, &'static str>,
    n: u32,
    shifted: bool,
) -> Map<String, Value> {
    fn periods<'a>(
        replay: &'a Result<Replay, &'static str>,
        shifted: bool,
    ) -> Option<&'a [Period]> {
        replay.as_ref().ok().map(|r| {
            if shifted {
                &r.shifted[..]
            } else {
                &r.baseline[..]
            }
        })
    }
    let dev = periods(development, shifted);
    let held = periods(holdout, shifted);
    let full_sample = dev.and_then(sample);
    let doubled = dev.and_then(|rows| total(rows.iter().map(|row| row.stressed)));
    let windows = dev.and_then(|rows| windows(study, declaration, rows));
    let starts = windows.map(|windows| windows.map(|window| window.start_ms));
    let cutoff = declaration.knowledge_cutoff;
    let contaminated = starts.map(|starts| starts.map(|start| start < cutoff));
    let profitable: Option<[bool; 6]> = windows.and_then(|windows| {
        windows
            .into_iter()
            .map(|window| window.profitable)
            .collect::<Option<Vec<_>>>()?
            .try_into()
            .ok()
    });
    let holdout_start = declaration.time(declaration.development_bars()).ok();
    let t = full_sample
        .as_ref()
        .map(SharpeSample::t_statistic)
        .filter(|t| t.is_finite());
    // IID zero-Sharpe reference variance at the candidate's observation count.
    // The raw ledger count includes failures and never discounts correlations.
    let dsr = full_sample
        .and_then(|s| {
            let observations = f64::from(u32::try_from(dev?.len()).ok()?);
            s.psr(deflation_benchmark(
                1.0 / (observations - 1.0),
                f64::from(n),
            )?)
        })
        .filter(|dsr| dsr.is_finite());
    let dev_reason = development.as_ref().err().copied();
    let mut walk_forward = gate_value(
        profitable.map(|values| values.into_iter().filter(|pass| *pass).count()),
        json!({"windows": 6, "profitable_gte": 5}),
        |count| *count >= 5,
        dev_reason.unwrap_or("invalid_splits"),
    );
    walk_forward.insert("profitable_by_window".into(), json!(profitable));
    walk_forward.insert("start_ms_by_window".into(), json!(starts));
    walk_forward.insert("contaminated_by_window".into(), json!(contaminated));
    flag_contamination(
        &mut walk_forward,
        contaminated.is_some_and(|windows| windows.contains(&true)),
    );
    let mut unseen_data = gate_value(
        held.and_then(sample).map(|s| s.sharpe()),
        json!({"last_percent": 30, "sharpe_gte": 0.5}),
        |s| *s >= 0.5,
        holdout
            .as_ref()
            .err()
            .copied()
            .unwrap_or("undefined_sharpe"),
    );
    unseen_data.insert("start_ms".into(), json!(holdout_start));
    flag_contamination(
        &mut unseen_data,
        holdout_start.is_some_and(|start| start < cutoff),
    );
    let result = json!({
        "sample_size": gate_value(dev.map(|rows| rows.iter().filter(|row| row.traded).count()),
            json!({"minimum_round_trips": 100}), |count| *count >= 100, dev_reason.unwrap_or("unavailable")),
        "costs": gate_value(doubled.map(|net| net.to_canonical_string()),
            json!({"multiplier": 2, "net_return_gt": "0"}), |_| doubled.zip(Dec::parse("0").ok())
                .is_some_and(|(net, zero)| net.compare(&zero).is_gt()), dev_reason.unwrap_or("invalid_total")),
        "unseen_data": unseen_data,
        "walk_forward": walk_forward,
        "significance": gate_value(t, json!({"t_gt": 3.0}), |t| *t > 3.0, dev_reason.unwrap_or("undefined_t")),
        "selection_bias": gate_value(dsr, json!({"dsr_gte": 0.95}), |dsr| *dsr >= 0.95,
            dev_reason.unwrap_or("undefined_dsr")),
    });
    match result {
        Value::Object(gates) => gates,
        _ => Map::new(),
    }
}
