//! Binary64 is confined to the report-only statistical boundary here.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

use std::collections::BTreeMap;

use glitch_num::Dec;
use glitch_stats::{SharpeSample, deflation_benchmark, effective_trial_count};
use serde::{Deserialize, Serialize};

use super::{EvidenceError, TrialOutcome};
use crate::study::{Cell, StudyDeclaration, StudyError};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DailyReturns {
    first_utc_day: u32,
    net_returns: Vec<String>,
}

impl DailyReturns {
    pub(super) fn new(first_utc_day: u32, returns: &[&str]) -> Result<Self, EvidenceError> {
        let series = Self {
            first_utc_day,
            net_returns: returns.iter().map(|value| (*value).to_owned()).collect(),
        };
        series.values().ok_or(EvidenceError::InvalidDailyReturns)?;
        Ok(series)
    }

    fn values(&self) -> Option<Vec<f64>> {
        let days = u32::try_from(self.net_returns.len()).ok()?;
        self.first_utc_day.checked_add(days.checked_sub(1)?)?;
        self.net_returns
            .iter()
            .map(|text| statistical_return(text))
            .collect()
    }
}

fn statistical_return(text: &str) -> Option<f64> {
    let decimal = Dec::parse(text).ok()?;
    let value = decimal.to_canonical_string().parse::<f64>().ok()?;
    if !value.is_finite() || value < -1.0 {
        return None;
    }
    let round_trip = Dec::parse(&format!("{value:e}")).ok()?;
    decimal.compare(&round_trip).is_eq().then_some(value)
}

#[derive(Serialize)]
struct Row<'a> {
    cell: &'a Cell,
    outcome: Option<TrialOutcome>,
    days: Option<usize>,
    first_utc_day: Option<u32>,
    sharpe: Option<f64>,
    psr_zero: Option<f64>,
    t_statistic: Option<f64>,
    absolute_t_above_three: Option<bool>,
    deflation_status: &'static str,
    reason: Option<&'static str>,
    dsr: Option<f64>,
    dsr_raw_n: Option<f64>,
}

#[derive(Serialize)]
struct Report<'a> {
    version: u8,
    report_only: bool,
    declaration_sha256: &'a str,
    frequency: &'static str,
    effective_n_method: &'static str,
    floating_point_fields: &'static [&'static str],
    raw_n: u32,
    inherited_trials: Option<u32>,
    effective_n: Option<f64>,
    benchmark: Option<f64>,
    benchmark_raw_n: Option<f64>,
    rows: Vec<Row<'a>>,
}

pub(super) fn report(
    study: &StudyDeclaration,
    results: BTreeMap<&Cell, (TrialOutcome, Option<&DailyReturns>)>,
) -> Result<String, EvidenceError> {
    let mut rows = Vec::new();
    let mut family = Vec::new();
    let mut samples = Vec::new();
    let mut window = None;
    let mut aligned = true;
    for cell in study.cells() {
        let (outcome, series) = results
            .get(cell)
            .map_or((None, None), |(outcome, series)| (Some(*outcome), *series));
        let values = series
            .map(|series| series.values().ok_or(EvidenceError::InvalidDailyReturns))
            .transpose()?;
        let sample = values.as_deref().and_then(SharpeSample::from_returns);
        let mut reason = Some(if outcome.is_none() {
            "pending_trial"
        } else if series.is_none() {
            "missing_daily_returns"
        } else {
            "insufficient_or_degenerate_daily_returns"
        });
        if let (Some(series), Some(values), Some(_)) = (series, values, sample.as_ref()) {
            let coverage = (series.first_utc_day, values.len());
            aligned &= *window.get_or_insert(coverage) == coverage;
            family.push(values);
            reason = None;
        }
        let t_statistic = sample
            .as_ref()
            .map(SharpeSample::t_statistic)
            .filter(|t| t.is_finite());
        rows.push(Row {
            cell,
            outcome,
            days: series.map(|series| series.net_returns.len()),
            first_utc_day: series.map(|series| series.first_utc_day),
            sharpe: sample.as_ref().map(SharpeSample::sharpe),
            psr_zero: sample.as_ref().and_then(|sample| sample.psr(0.0)),
            t_statistic,
            absolute_t_above_three: t_statistic.map(|t| t.abs() > 3.0),
            deflation_status: "not_deflatable",
            reason,
            dsr: None,
            dsr_raw_n: None,
        });
        samples.push(sample);
    }
    let family_reason = if study.inherited_trial_count().is_some_and(|count| count > 0) {
        Some("inherited_trials_without_daily_returns")
    } else if family.len() != rows.len() {
        Some("incomplete_trial_family")
    } else if !aligned {
        Some("misaligned_daily_windows")
    } else {
        None
    };
    let (effective_n, benchmark, benchmark_raw_n) = if family_reason.is_none() {
        let member_returns: Vec<_> = family.iter().map(Vec::as_slice).collect();
        let effective = effective_trial_count(&member_returns);
        let n = f64::from(study.declared_trial_count());
        let mean = rows.iter().filter_map(|row| row.sharpe).sum::<f64>() / n;
        let variance = rows
            .iter()
            .filter_map(|row| row.sharpe)
            .map(|sharpe| (sharpe - mean).powi(2))
            .sum::<f64>()
            / n;
        (
            effective,
            effective.and_then(|count| deflation_benchmark(variance, count)),
            deflation_benchmark(variance, n),
        )
    } else {
        (None, None, None)
    };
    for (row, sample) in rows.iter_mut().zip(samples) {
        if let (Some(benchmark), Some(raw), Some(sample)) = (benchmark, benchmark_raw_n, sample) {
            row.dsr = sample.psr(benchmark);
            row.dsr_raw_n = sample.psr(raw);
            row.deflation_status = "deflatable";
        } else {
            row.reason = row.reason.or(family_reason).or(Some("undefined_benchmark"));
        }
    }
    Ok(serde_json::to_string(&Report {
        version: 1,
        report_only: true,
        declaration_sha256: study.sha256(),
        frequency: "utc_day",
        effective_n_method: "bailey_lopez_de_prado_mean_correlation_clamped_v1",
        floating_point_fields: &[
            "effective_n",
            "benchmark",
            "sharpe",
            "psr_zero",
            "t_statistic",
            "dsr",
            "benchmark_raw_n",
            "dsr_raw_n",
        ],
        raw_n: study.declared_trial_count(),
        inherited_trials: study.inherited_trial_count(),
        effective_n,
        benchmark,
        benchmark_raw_n,
        rows,
    })
    .map_err(StudyError::from)?)
}
