//! Offline queue-imbalance variant declarations and Lab trial evidence.

use std::{collections::BTreeMap, path::Path};

use glitch_canon::{Jcs, Strict, sha256_file, sha256_hex};
use glitch_collect::ticks::{
    imbalance::{
        GuardedArchiveReport, LogisticPlan, PermutationOutcome, evaluate_archive_with_permutation,
    },
    sampling::{PROBE_DELAY_MS, SamplingPlan},
    verify_archive_identity,
};
use glitch_stats::permutation::PermutationPlan;
use glitch_store::ArtifactStore;
use serde::{Deserialize, Serialize};
use serde_json::json;

use glitch_lab::{
    evidence::{EvidenceError, TrialLedger, TrialOutcome},
    study::StudyDeclaration,
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    version: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    measured_latency_ms: Option<u64>,
    archive_declaration_sha256: String,
    archive_summary_sha256: String,
    variants: Vec<Variant>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Variant {
    sampling: SamplingPlan,
    logistic: LogisticPlan,
    permutation: PermutationPlan,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
enum Evidence {
    Evaluated { report: Box<GuardedArchiveReport> },
    Failed { reason: String },
}

fn valid_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Freeze all variants and the evaluator identity before opening the capture.
/// A terminal result is immutable. A corrected input needs a new declaration.
fn run(
    input: &[u8],
    capture: &Path,
    registry: &Path,
    artifacts: &Path,
    evaluator_sha256: &str,
    at_ms: i64,
) -> Result<String, Box<dyn std::error::Error>> {
    let plan: Plan = Strict::decode(input)?;
    let minimum_delay_ms = match (plan.version, plan.measured_latency_ms) {
        (1, None) => PROBE_DELAY_MS,
        (2, Some(latency)) => PROBE_DELAY_MS
            .checked_add(latency)
            .ok_or("1000 ms plus measured latency overflows")?,
        _ => return Err("version 1 omits measured latency and version 2 requires it".into()),
    };
    if !valid_digest(&plan.archive_declaration_sha256)
        || !valid_digest(&plan.archive_summary_sha256)
        || !valid_digest(evaluator_sha256)
        || !(1..=100_000).contains(&plan.variants.len())
    {
        return Err("invalid queue-imbalance study digest or variant count".into());
    }
    let mut variants = BTreeMap::new();
    for variant in &plan.variants {
        let digest = sha256_hex(canonical_json(variant)?.as_bytes());
        if variants.insert(digest, variant).is_some() {
            return Err("duplicate queue-imbalance variant".into());
        }
    }
    let manifest = canonical_json(&json!({"evaluator_sha256": evaluator_sha256, "plan": plan}))?;
    let manifest_sha256 = sha256_hex(manifest.as_bytes());
    let study = StudyDeclaration::from_json(&serde_json::to_vec(&json!({
        "id": format!("queue-imbalance-{manifest_sha256}"),
        "declared_trials": variants.len(),
        "splitter": "receipt_clock_ten_minute_purged_walk_forward",
        "cost_cases": ["midpoint_direction_without_execution"],
        "delays": ["per_variant"],
        "controls": ["constant_half", "delayed_fixed_queue_imbalance_threshold"],
        "thresholds": {"frozen_control_abs_imbalance": "0.6"},
        "layers": {},
        "grid": {"variant_sha256": variants.keys().collect::<Vec<_>>()}
    }))?)?;

    std::fs::create_dir_all(artifacts)?;
    let artifacts = ArtifactStore::new(artifacts);
    artifacts.put(manifest.as_bytes())?;
    let mut ledger = TrialLedger::open(registry, &artifacts, &study)?;
    let recorded = ledger.recorded_outcomes()?;
    for cell in study
        .cells()
        .iter()
        .filter(|cell| !recorded.contains_key(*cell))
    {
        let variant = cell
            .get("variant_sha256")
            .and_then(|digest| variants.get(digest))
            .ok_or("declared variant is missing")?;
        let (outcome, evidence) = evaluate(capture, &plan, variant, minimum_delay_ms);
        let digest = artifacts.put(canonical_json(&evidence)?.as_bytes())?;
        match ledger.record_artifact(cell, outcome, digest, at_ms) {
            Ok(()) | Err(EvidenceError::DuplicateCell) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(ledger.audit_snapshot()?)
}

fn evaluate(
    capture: &Path,
    plan: &Plan,
    variant: &Variant,
    minimum_delay_ms: u64,
) -> (TrialOutcome, Evidence) {
    if plan.measured_latency_ms.is_some() && variant.sampling.delay_ms < minimum_delay_ms {
        return (
            TrialOutcome::Failed,
            Evidence::Failed {
                reason: format!(
                    "sampling delay of {} ms is below 1000 ms plus measured latency ({minimum_delay_ms} ms total)",
                    variant.sampling.delay_ms
                ),
            },
        );
    }
    let result = verify_archive_identity(
        capture,
        &plan.archive_declaration_sha256,
        &plan.archive_summary_sha256,
    )
    .map_err(|error| error.to_string())
    .and_then(|()| {
        evaluate_archive_with_permutation(
            capture,
            &variant.sampling,
            &variant.logistic,
            &variant.permutation,
        )
        .map_err(|error| error.to_string())
    });
    let reason = match result {
        Ok(report)
            if report.evaluation.declaration_sha256 == plan.archive_declaration_sha256
                && report.evaluation.summary_sha256 == plan.archive_summary_sha256 =>
        {
            let outcome = match report.permutation {
                PermutationOutcome::Scored { .. } => TrialOutcome::Scored,
                PermutationOutcome::Unavailable { .. } => TrialOutcome::Unavailable,
            };
            return (
                outcome,
                Evidence::Evaluated {
                    report: Box::new(report),
                },
            );
        }
        Ok(_) => "verified capture hashes differ from the study declaration".into(),
        Err(reason) => reason,
    };
    (TrialOutcome::Failed, Evidence::Failed { reason })
}

fn canonical_json(value: &impl Serialize) -> Result<String, Box<dyn std::error::Error>> {
    Ok(Jcs::encode(&Strict::value(&serde_json::to_vec(value)?)?)?)
}

pub(crate) fn command(
    plan: &Path,
    capture: &Path,
    registry: &Path,
    artifacts: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let digest = sha256_file(std::env::current_exe()?)?;
    let at_ms = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis(),
    )?;
    let report = run(
        &std::fs::read(plan)?,
        capture,
        registry,
        artifacts,
        &digest,
        at_ms,
    )?;
    println!("{report}");
    Ok(())
}

#[cfg(test)]
#[path = "imbalance_study_test.rs"]
mod tests;
