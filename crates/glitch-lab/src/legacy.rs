//! Offline archival import. Recorded results are opaque artifacts.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub use glitch_canon::sha256_hex as digest;
use glitch_store::{ArtifactStore, Registry, Table};
use serde_json::{Value, json};

mod counts;

const BASELINES: &str = include_str!("committed-provenance.sha256");

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Store(#[from] glitch_store::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Invalid(String),
}

fn io_at<T>(path: &Path, result: io::Result<T>) -> Result<T, Error> {
    result.map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })
}

fn read(path: &Path) -> Result<Vec<u8>, Error> {
    if !io_at(path, fs::symlink_metadata(path))?.is_file() {
        return Err(Error::Invalid(format!(
            "{}: expected a regular file",
            path.display()
        )));
    }
    io_at(path, fs::read(path))
}

fn entries(path: &Path) -> Result<Vec<fs::DirEntry>, Error> {
    let metadata = match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        result => io_at(path, result)?,
    };
    if !metadata.is_dir() {
        return Err(Error::Invalid(format!(
            "{}: expected a directory",
            path.display()
        )));
    }
    let mut entries = io_at(path, fs::read_dir(path))?
        .map(|entry| io_at(path, entry))
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    Ok(entries)
}

fn parse_manifest(text: &str) -> Result<BTreeMap<&str, &str>, Error> {
    let mut map = BTreeMap::new();
    if text.is_empty() || !text.ends_with('\n') || text.contains('\r') {
        return Err(Error::Invalid("invalid SHA-256 manifest format".into()));
    }
    for line in text.lines() {
        let (hash, path) = line
            .split_once("  ")
            .filter(|(hash, path)| {
                hash.len() == 64
                    && hash
                        .bytes()
                        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
                    && !path.contains('\\')
                    && !path.split('/').any(|part| matches!(part, "" | "." | ".."))
            })
            .ok_or_else(|| Error::Invalid(format!("invalid manifest entry: {line}")))?;
        if map.insert(path, hash).is_some() {
            return Err(Error::Invalid(format!("duplicate manifest path: {path}")));
        }
    }
    Ok(map)
}

fn code_maps(value: &Value, pointer: &str, maps: &mut BTreeMap<String, Value>) {
    match value {
        Value::Object(object) => {
            for (key, child) in object {
                let pointer = format!("{pointer}/{}", key.replace('~', "~0").replace('/', "~1"));
                if key == "code_sha256" {
                    maps.insert(pointer.clone(), child.clone());
                }
                code_maps(child, &pointer, maps);
            }
        }
        Value::Array(values) => {
            for (index, child) in values.iter().enumerate() {
                code_maps(child, &format!("{pointer}/{index}"), maps);
            }
        }
        _ => {}
    }
}

fn matches_freeze(value: &Value, frozen: &BTreeMap<&str, &str>) -> bool {
    value.as_object().is_some_and(|map| {
        !map.is_empty()
            && map.iter().all(|(name, hash)| {
                let path = if name.contains('/') {
                    name.clone()
                } else {
                    format!("quant/{name}")
                };
                frozen
                    .get(path.as_str())
                    .is_some_and(|expected| hash.as_str() == Some(*expected))
            })
    })
}

fn provenance(name: &str) -> bool {
    matches!(name, "declaration.json" | "provenance.json")
        || name.ends_with("-declaration.json")
        || name.ends_with("-provenance.json")
}

fn ledger_index(bytes: &[u8]) -> Vec<Value> {
    String::from_utf8_lossy(bytes)
        .lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let line = line.trim();
            let number = index + 1;
            if let Some((_, heading)) = line.split_once(' ').filter(|(prefix, _)| {
                (1..=6).contains(&prefix.len()) && prefix.bytes().all(|byte| byte == b'#')
            }) {
                Some(json!({"line": number, "heading": heading}))
            } else if line.starts_with('|') && line.ends_with('|') {
                Some(json!({"line": number, "table": true}))
            } else {
                None
            }
        })
        .collect()
}

// Trial JSON names emitted by the legacy strategy batch and replications.
const TRIAL_NAMES: &[&str] = &[
    "trend_8_32",
    "trend_16_64",
    "trend_24_96",
    "reversion_24_1pct",
    "reversion_48_2pct",
    "breakout_24_12",
    "breakout_72_24",
    "breakout_168_48",
    "trend_filter_24_96",
    "momentum_24_1pct",
    "momentum_72_2pct",
    "zscore_48_2",
    "zscore_168_2",
    "funding_carry_24",
    "alvarez_rsi5_hourly",
    "bollinger_squeeze_hourly",
    "btc_session_reversal",
    "connors_r2_hourly",
    "eth_session_reversal",
    "reversal_15m",
];

fn discover(root: &Path) -> Result<BTreeMap<String, Vec<PathBuf>>, Error> {
    let mut studies = BTreeMap::<_, Vec<_>>::new();
    for entry in entries(&root.join("docs/experiments"))? {
        let filename = entry.file_name();
        let Some(name) = filename.to_str() else {
            continue;
        };
        let study = [
            "-declaration.json",
            "-provenance.json",
            "-results.json",
            "-ledger.md",
            ".md",
        ]
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix));
        if let Some(study) = study {
            studies
                .entry(study.to_owned())
                .or_default()
                .push(entry.path());
        }
    }
    for directory in entries(&root.join("reports"))? {
        if !io_at(&directory.path(), directory.file_type())?.is_dir() {
            continue;
        }
        let id = directory.file_name();
        let Some(id) = id.to_str() else { continue };
        for entry in entries(&directory.path())? {
            let filename = entry.file_name();
            let Some(name) = filename.to_str() else {
                continue;
            };
            if provenance(name)
                || matches!(
                    name,
                    "collection.json"
                        | "data-hashes.json"
                        | "summary.json"
                        | "result.json"
                        | "results.json"
                        | "ledger.md"
                )
                || [
                    "-result.json",
                    "-results.json",
                    "-report.json",
                    "-ledger.md",
                ]
                .iter()
                .any(|suffix| name.ends_with(suffix))
                || name
                    .strip_suffix(".json")
                    .and_then(|stem| stem.rsplit_once('-'))
                    .is_some_and(|(_, trial)| TRIAL_NAMES.contains(&trial))
            {
                studies.entry(id.to_owned()).or_default().push(entry.path());
            }
        }
    }
    Ok(studies)
}

fn changed_provenance(
    registry: &mut Registry,
    path: &str,
    hash: &str,
    baselines: &BTreeMap<&str, &str>,
) -> Result<bool, Error> {
    if let Some(expected) = baselines.get(path) {
        return Ok(*expected != hash);
    }
    let identity = format!("legacy-provenance-v1:{path}");
    let baseline = registry.get_or_append(
        Table::Inspections,
        0,
        &identity,
        &json!({"source_path": path, "sha256": hash}),
    )?;
    let payload: Value = serde_json::from_str(&baseline.payload_json)?;
    Ok(payload.get("sha256").and_then(Value::as_str) != Some(hash))
}

fn read_manifest(root: &Path) -> Result<Vec<u8>, Error> {
    for parent in ["docs", "provenance"] {
        let path = root.join(parent);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound && parent == "docs" => {}
            result => {
                io_at(&path, result)?;
                return Err(Error::Invalid(format!(
                    "{}: expected a directory",
                    path.display()
                )));
            }
        }
    }
    read(&root.join("provenance/python-initial.sha256"))
}

fn manifest_text(bytes: &[u8]) -> Result<&str, Error> {
    std::str::from_utf8(bytes).map_err(|error| Error::Invalid(error.to_string()))
}

fn relative_source<'a>(root: &Path, path: &'a Path) -> Result<&'a str, Error> {
    path.strip_prefix(root)
        .map_err(|error| Error::Invalid(error.to_string()))?
        .to_str()
        .ok_or_else(|| Error::Invalid(format!("non-UTF-8 path: {}", path.display())))
}

/// Validate and inventory the available legacy input without opening a registry.
pub fn preview(root: &Path) -> Result<Value, Error> {
    let manifest = read_manifest(root)?;
    parse_manifest(manifest_text(&manifest)?)?;
    let mut verified_counts = BTreeMap::new();
    let mut studies = Vec::new();
    for (study, paths) in discover(root)? {
        let mut files = Vec::new();
        for path in paths {
            let relative = relative_source(root, &path)?;
            let bytes = read(&path)?;
            if let Some((label, count)) = counts::check(relative, &bytes)? {
                verified_counts.insert(label, count);
            }
            files.push(json!({"source_path": relative, "sha256": digest(&bytes)}));
        }
        studies.push(json!({"study_id": study, "artifacts": files}));
    }
    Ok(json!({
        "dry_run": true,
        "freeze_manifest_sha256": digest(&manifest),
        "counts": verified_counts,
        "studies": studies,
    }))
}

/// Import byte-addressed artifacts and append one immutable registry run per study snapshot.
pub fn import(root: &Path, destination: &Path) -> Result<Vec<Value>, Error> {
    // The original manifest is part of the imported run identity.
    let manifest = read_manifest(root)?;
    let frozen = parse_manifest(manifest_text(&manifest)?)?;
    let baselines = parse_manifest(BASELINES)?;
    let studies = discover(root)?;
    let artifact_root = destination.join("artifacts");
    io_at(&artifact_root, fs::create_dir_all(&artifact_root))?;
    let artifacts = ArtifactStore::new(artifact_root);
    let mut registry = Registry::open_rw(&destination.join("registry.sqlite"))?;
    let freeze_manifest = artifacts.put(&manifest)?;
    let mut output = Vec::new();
    for (study, paths) in studies {
        let mut files = Vec::new();
        let mut has_maps = false;
        let mut valid = true;
        for path in paths {
            let relative = relative_source(root, &path)?;
            let bytes = read(&path)?;
            let hash = artifacts.put(&bytes)?;
            let mut maps = BTreeMap::new();
            let mut changed = false;
            let mut parse_error = false;
            if provenance(relative.rsplit('/').next().unwrap_or(relative)) {
                changed = changed_provenance(&mut registry, relative, &hash, &baselines)?;
                match serde_json::from_slice::<Value>(&bytes) {
                    Ok(value) if value.is_object() => code_maps(&value, "", &mut maps),
                    _ => parse_error = true,
                }
            }
            has_maps |= !maps.is_empty();
            valid &=
                !changed && !parse_error && maps.values().all(|map| matches_freeze(map, &frozen));
            let index = if relative.ends_with(".md") {
                ledger_index(&bytes)
            } else {
                Vec::new()
            };
            // Store each raw map as text so even malformed historical numbers can be indexed
            // without introducing unsafe numbers into the canonical registry payload.
            let maps = maps
                .into_iter()
                .map(|(key, map)| {
                    let text = match map {
                        Value::Object(ref fields) if fields.values().all(Value::is_string) => map,
                        _ => Value::String(map.to_string()),
                    };
                    (key, text)
                })
                .collect::<BTreeMap<_, _>>();
            files.push(json!({
                "source_path": relative, "sha256": hash, "code_sha256": maps,
                "provenance_file_changed": changed, "provenance_parse_error": parse_error,
                "ledger_index": index,
            }));
        }
        let run = json!({
            "schema_version": 1, "study_id": study, "provenance": "imported_legacy",
            "badge": "STALE", "live_eligible": false,
            "frozen_source": if has_maps && valid { "valid_under_frozen_source" } else { "mismatch" },
            "freeze_manifest_sha256": freeze_manifest, "artifacts": files,
            "replay": {"command": "replay-legacy", "study_id": study, "implemented": false},
        });
        let identity = format!("legacy-run-v1:{}", digest(&serde_json::to_vec(&run)?));
        let record = registry.get_or_append(Table::Runs, 0, &identity, &run)?;
        output.push(json!({"id": record.id, "run": run}));
    }
    Ok(output)
}
