//! Offline provenance and chronology checks for legacy prospective studies.
//!
//! Inspection validates the declaration and snapshot envelopes. The market
//! payloads still require validation before any replay or accounting.
use glitch_canon::{Strict, sha256_hex};
use rustix::fs::{Mode, OFlags};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use thiserror::Error;

const HOUR_MS: i64 = 3_600_000;
const WARMUP_HOURS: i64 = 180;
const MAX_ARRIVAL_GAP_MS: i64 = 3_720_000;
const HORIZON_MS: i64 = 90 * 24 * HOUR_MS;
const MAX_BYTES: u64 = 16 * 1024 * 1024;
const CLASSIFICATION: &str = "prospective_public_observations";

const MARKETS: [(&str, &str); 11] = [
    ("BTC", "crypto"),
    ("ETH", "crypto"),
    ("SOL", "crypto"),
    ("xyz:GOLD", "commodity"),
    ("xyz:SILVER", "commodity"),
    ("xyz:CL", "commodity"),
    ("xyz:COPPER", "commodity"),
    ("xyz:SP500", "index"),
    ("xyz:XYZ100", "index"),
    ("xyz:NVDA", "stock"),
    ("xyz:TSLA", "stock"),
];

const REQUIRED_MODULES: [&str; 9] = [
    "forward.py",
    "observe.py",
    "data.py",
    "batch.py",
    "candidates.py",
    "experiment.py",
    "strategy.py",
    "paper.py",
    "statistics.py",
];

#[derive(Debug, Error)]
pub enum IntakeError {
    #[error("{0}")]
    Invalid(String),
    #[error("{file}: {source}")]
    Json {
        file: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("Could not list study snapshots: {0}")]
    Directory(#[from] io::Error),
}

#[derive(Debug, PartialEq, Eq)]
pub struct StudyIntake {
    pub declaration_sha256: String,
    pub snapshots: Vec<SnapshotStamp>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct SnapshotStamp {
    pub file: String,
    pub sha256: String,
    pub started_at_ms: i64,
    pub completed_at_ms: i64,
    /// True for the first snapshot and for timely successors in the next UTC hour.
    pub consecutive: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeclarationMetadata {
    network: String,
    declared_at_ms: i64,
    earliest_judgment_ms: i64,
    code_sha256: BTreeMap<String, Value>,
    #[serde(rename = "limitation")]
    _limitation: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SnapshotEnvelope {
    schema_version: u32,
    classification: String,
    network: String,
    declaration_sha256: String,
    started_at_ms: i64,
    completed_at_ms: i64,
    closed_history_start_ms: i64,
    closed_history_end_ms: i64,
    earliest_judgment_ms: i64,
    snapshot_atomic: bool,
    live_eligible: bool,
    performance_evaluated: bool,
    #[serde(rename = "complete")]
    _complete: bool,
    #[serde(rename = "limitation")]
    _limitation: Value,
    markets: Vec<Value>,
    snapshot_file: String,
}

/// Checks a local study against the Python modules in the trusted
/// `frozen_source` directory. All identities hash the original file bytes.
pub fn inspect_study(study: &Path, frozen_source: &Path) -> Result<StudyIntake, IntakeError> {
    let (metadata, declaration_sha256) = declaration(study, frozen_source)?;
    let mut paths = Vec::new();
    for entry in fs::read_dir(study)? {
        let name = entry?.file_name();
        let bytes = name.as_encoded_bytes();
        if bytes.starts_with(b"snapshot-") && bytes.ends_with(b".json") {
            let name = name.to_str().ok_or_else(invalid_filename)?;
            paths.push((
                filename_start(name).ok_or_else(invalid_filename)?,
                name.to_owned(),
            ));
        }
    }
    paths.sort_unstable();
    require(
        !paths.is_empty(),
        "Study requires at least one observation snapshot",
    )?;

    let mut snapshots: Vec<SnapshotStamp> = Vec::with_capacity(paths.len());
    for (started_at_ms, file) in paths {
        let raw = read_study_file(&study.join(&file), &file)?;
        let snapshot: SnapshotEnvelope =
            Strict::decode(&raw).map_err(|source| IntakeError::Json {
                file: file.clone(),
                source,
            })?;
        validate_snapshot(
            &snapshot,
            &metadata,
            &declaration_sha256,
            &file,
            started_at_ms,
        )?;
        let mut consecutive = true;
        if let Some(previous) = snapshots.last() {
            let distance = started_at_ms / HOUR_MS - previous.started_at_ms / HOUR_MS;
            require(
                distance > 0 && started_at_ms > previous.completed_at_ms,
                "Duplicate observation hour or overlapping/disordered snapshot chronology",
            )?;
            consecutive =
                distance == 1 && started_at_ms - previous.started_at_ms <= MAX_ARRIVAL_GAP_MS;
        }
        snapshots.push(SnapshotStamp {
            file,
            sha256: sha256_hex(&raw),
            started_at_ms,
            completed_at_ms: snapshot.completed_at_ms,
            consecutive,
        });
    }
    Ok(StudyIntake {
        declaration_sha256,
        snapshots,
    })
}

fn declaration(
    study: &Path,
    frozen_source: &Path,
) -> Result<(DeclarationMetadata, String), IntakeError> {
    let file = "declaration.json";
    let raw = read_study_file(&study.join(file), file)?;
    let mut row: Value = Strict::decode(&raw).map_err(|source| IntakeError::Json {
        file: file.into(),
        source,
    })?;
    let fields = row
        .as_object_mut()
        .ok_or_else(|| IntakeError::Invalid("Expected declaration object".into()))?;
    require(
        fields.contains_key("forward_protocol"),
        "Study has no predeclared forward_protocol; old observations cannot be retrofitted",
    )?;
    let expected_markets: Vec<_> = MARKETS
        .iter()
        .map(|(coin, asset_class)| json!({"coin": coin, "asset_class": asset_class}))
        .collect();
    for (key, value) in [
        ("schema_version", json!(1)),
        ("classification", json!(CLASSIFICATION)),
        ("markets", json!(expected_markets)),
        ("candidate", json!("breakout_168_48")),
        ("controls", json!({"flat": 0, "long": 1, "short": -1})),
        ("warmup_hours", json!(WARMUP_HOURS)),
        ("minimum_horizon_days", json!(90)),
        ("minimum_closed_positions_per_market", json!(30)),
        ("minimum_horizon_is_not_sufficient_evidence", json!(true)),
        ("max_book_age_ms", json!(30_000)),
        ("max_future_clock_skew_ms", json!(2_000)),
        ("snapshot_atomic", json!(false)),
        ("live_eligible", json!(false)),
        ("forward_protocol", protocol()),
    ] {
        if fields.remove(key).as_ref() != Some(&value) {
            return Err(IntakeError::Invalid(format!(
                "Declaration {key} differs from the frozen forward protocol"
            )));
        }
    }
    let metadata: DeclarationMetadata =
        serde_json::from_value(row).map_err(|source| IntakeError::Json {
            file: file.into(),
            source,
        })?;
    require(
        matches!(metadata.network.as_str(), "mainnet" | "testnet"),
        "Declaration network must be mainnet or testnet",
    )?;
    require(
        metadata.declared_at_ms >= 0,
        "declared_at_ms must be a nonnegative integer",
    )?;
    require(
        metadata.declared_at_ms.checked_add(HORIZON_MS) == Some(metadata.earliest_judgment_ms),
        "Declaration judgment horizon must be 90 days",
    )?;
    require(
        REQUIRED_MODULES
            .iter()
            .all(|name| metadata.code_sha256.contains_key(*name)),
        "Declaration requires frozen evaluator and collector code hashes",
    )?;
    for (name, declared) in &metadata.code_sha256 {
        let valid = name.strip_suffix(".py").is_some_and(|stem| {
            !stem.is_empty()
                && stem
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
        });
        require(valid, "Code hash filename must be a local Python module")?;
        let path = frozen_source.join(name);
        // Match the legacy source hashing rule, which resolves installed module symlinks.
        let actual = if path.is_file() {
            glitch_canon::sha256_file(&path).ok()
        } else {
            None
        };
        if actual
            .as_deref()
            .zip(declared.as_str())
            .is_none_or(|(a, b)| a != b)
        {
            return Err(IntakeError::Invalid(format!(
                "Study code hash mismatch: {name}; use the frozen code or a new study"
            )));
        }
    }
    Ok((metadata, sha256_hex(&raw)))
}

fn protocol() -> Value {
    json!({
        "version": 1,
        "initial_balance_usdc": "100",
        "entry_notional_usdc": "25",
        "candidate": "breakout_168_48",
        "controls": ["flat", "long", "short"],
        "cadence_ms": HOUR_MS,
        "max_arrival_gap_ms": MAX_ARRIVAL_GAP_MS,
        "cost_cases": {
            "base": {
                "native_taker_fee_bps": "4.5",
                "rwa_taker_fee_bps": "9",
                "adverse_slippage_bps": "2",
                "discard_funding_receipts": false
            },
            "stress": {
                "native_taker_fee_bps": "9",
                "rwa_taker_fee_bps": "27",
                "adverse_slippage_bps": "10",
                "discard_funding_receipts": true
            }
        },
        "funding_valuation": "candle_high_for_debits_low_for_credits_proxy",
        "fill_model": "next_observed_book_full_depth_or_no_fill"
    })
}

fn validate_snapshot(
    snapshot: &SnapshotEnvelope,
    declaration: &DeclarationMetadata,
    digest: &str,
    name: &str,
    started: i64,
) -> Result<(), IntakeError> {
    require(
        snapshot.snapshot_file == name && snapshot.started_at_ms == started,
        "Snapshot filename differs from its recorded identity or start timestamp",
    )?;
    require(
        snapshot.schema_version == 1,
        "Snapshot schema_version must be 1",
    )?;
    require(
        snapshot.classification == CLASSIFICATION,
        "Snapshot classification differs from declaration",
    )?;
    require(
        snapshot.network == declaration.network,
        "Snapshot network differs from declaration",
    )?;
    require(
        snapshot.earliest_judgment_ms == declaration.earliest_judgment_ms,
        "Snapshot earliest_judgment_ms differs from declaration",
    )?;
    require(
        snapshot.declaration_sha256 == digest,
        "Snapshot declaration hash mismatch",
    )?;
    require(
        !snapshot.snapshot_atomic && !snapshot.live_eligible && !snapshot.performance_evaluated,
        "Expected read-only non-atomic observation snapshot",
    )?;
    require(
        declaration.declared_at_ms <= started && started <= snapshot.completed_at_ms,
        "Snapshot must follow declaration and have ordered timestamps",
    )?;
    let end = started / HOUR_MS * HOUR_MS;
    require(
        snapshot.closed_history_end_ms == end
            && snapshot.closed_history_start_ms >= 0
            && snapshot.closed_history_start_ms == end - WARMUP_HOURS * HOUR_MS,
        "Snapshot must contain exactly the preceding 180 closed hourly candles",
    )?;
    require(
        snapshot.markets.len() == MARKETS.len(),
        "Every declared market must remain present, including failed markets",
    )?;
    for (row, (coin, class)) in snapshot.markets.iter().zip(MARKETS) {
        require(
            row.get("coin").and_then(Value::as_str) == Some(coin)
                && row.get("asset_class").and_then(Value::as_str) == Some(class),
            "Market identity/order differs from declaration",
        )?;
    }
    Ok(())
}

fn filename_start(name: &str) -> Option<i64> {
    let (time, uuid) = name
        .strip_prefix("snapshot-")?
        .strip_suffix(".json")?
        .split_once('-')?;
    if time.is_empty()
        || !time.bytes().all(|byte| byte.is_ascii_digit())
        || uuid.len() != 32
        || !uuid
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return None;
    }
    time.parse().ok()
}

fn invalid_filename() -> IntakeError {
    IntakeError::Invalid("Snapshot filename must contain its start timestamp and UUID".into())
}

fn read_study_file(path: &Path, name: &str) -> Result<Vec<u8>, IntakeError> {
    let invalid = || {
        IntakeError::Invalid(format!(
            "Expected regular local declaration or snapshot file: {name}"
        ))
    };
    let fd = rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| invalid())?;
    let file = File::from(fd);
    if !file.metadata().map_err(|_| invalid())?.is_file() {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| IntakeError::Invalid(format!("Could not read {name}: {error}")))?;
    require(bytes.len() as u64 <= MAX_BYTES, "JSON exceeds 16 MiB limit")?;
    Ok(bytes)
}

fn require(condition: bool, message: &str) -> Result<(), IntakeError> {
    if condition {
        Ok(())
    } else {
        Err(IntakeError::Invalid(message.into()))
    }
}
