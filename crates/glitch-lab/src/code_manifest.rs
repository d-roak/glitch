use flate2::read::DeflateDecoder;
use glitch_canon::{manifest::CodeManifest, sha256_hex};
use glitch_store::ArtifactStore;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("invalid source input: {0}")]
    Invalid(String),
    #[error("{0} failed: {1}")]
    Command(String, String),
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("invalid Cargo metadata: {0}")]
    Metadata(#[from] serde_json::Error),
}

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    resolve: Resolve,
    workspace_root: PathBuf,
}

#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    manifest_path: PathBuf,
    source: Option<String>,
}

#[derive(Deserialize)]
struct Resolve {
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
struct Node {
    id: String,
    dependencies: Vec<String>,
}

fn command(root: &Path, program: &str, args: &[&str]) -> Result<String, ManifestError> {
    let output = Command::new(program)
        .current_dir(root)
        .args(args)
        .output()
        .map_err(|error| ManifestError::Command(program.into(), error.to_string()))?;
    if !output.status.success() {
        return Err(ManifestError::Command(
            format!("{program} {}", args.join(" ")),
            String::from_utf8_lossy(&output.stderr).trim().into(),
        ));
    }
    String::from_utf8(output.stdout)
        .map_err(|error| ManifestError::Command(program.into(), error.to_string()))
}

fn read_hash(root: &Path, relative: &Path) -> Result<String, ManifestError> {
    let fail = |source| ManifestError::Io {
        path: relative.into(),
        source,
    };
    let invalid = || ManifestError::Invalid(relative.display().to_string());
    let mut path = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(invalid());
        };
        path.push(name);
        if fs::symlink_metadata(&path).map_err(fail)?.is_symlink() {
            return Err(invalid());
        }
    }
    let metadata = fs::metadata(&path).map_err(fail)?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    File::open(&path)
        .map_err(fail)?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(fail)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(invalid());
    }
    Ok(sha256_hex(&bytes))
}

fn source_file(path: &Path, packages: &BTreeMap<PathBuf, bool>) -> bool {
    if path == Path::new("Cargo.toml")
        || path == Path::new("Cargo.lock")
        || path == Path::new("rust-toolchain.toml")
    {
        return true;
    }
    if path.extension().is_none_or(|ext| ext != "rs")
        && path.file_name().is_none_or(|name| name != "Cargo.toml")
    {
        return false;
    }
    path.ancestors()
        .skip(1)
        .find_map(|dir| packages.get(dir))
        .copied()
        .unwrap_or(false)
}

pub fn collect_rust(root: &Path, entry_points: &[&str]) -> Result<CodeManifest, ManifestError> {
    let root = root.canonicalize().map_err(|source| ManifestError::Io {
        path: root.into(),
        source,
    })?;
    if entry_points.is_empty()
        || !command(&root, "git", &["rev-parse", "--show-prefix"])?
            .trim()
            .is_empty()
    {
        return Err(ManifestError::Invalid(
            "expected a checkout root and at least one package".into(),
        ));
    }
    let metadata: Metadata = serde_json::from_str(&command(
        &root,
        "cargo",
        &[
            "metadata",
            "--locked",
            "--offline",
            "--all-features",
            "--format-version=1",
        ],
    )?)?;
    if metadata.workspace_root != root {
        return Err(ManifestError::Invalid(
            "expected the Cargo workspace root".into(),
        ));
    }

    let mut pending = Vec::new();
    for name in entry_points {
        let mut matches = metadata.packages.iter().filter(|package| {
            package.name == *name
                && package.source.is_none()
                && package.manifest_path.starts_with(&root)
        });
        let Some(package) = matches.next().filter(|_| matches.next().is_none()) else {
            return Err(ManifestError::Invalid(format!(
                "missing or ambiguous local package {name}"
            )));
        };
        pending.push(package.id.as_str());
    }
    let graph: BTreeMap<_, _> = metadata
        .resolve
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), &node.dependencies))
        .collect();
    let mut closure = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if closure.insert(id) {
            let dependencies = graph
                .get(id)
                .ok_or_else(|| ManifestError::Invalid(format!("missing resolve node {id}")))?;
            pending.extend(dependencies.iter().map(String::as_str));
        }
    }

    let mut packages = BTreeMap::new();
    for package in metadata
        .packages
        .iter()
        .filter(|package| package.source.is_none())
    {
        let included = closure.contains(package.id.as_str());
        if let Some(dir) = package
            .manifest_path
            .parent()
            .and_then(|path| path.strip_prefix(&root).ok())
        {
            packages.insert(dir.into(), included);
        } else if included {
            return Err(ManifestError::Invalid(
                "closure contains a path dependency outside the checkout".into(),
            ));
        }
    }

    let tracked = command(&root, "git", &["ls-files", "-z", "--cached"])?;
    let mut files = BTreeMap::new();
    for name in tracked.split_terminator('\0') {
        let path = Path::new(name);
        if source_file(path, &packages) {
            files.insert(name.into(), read_hash(&root, path)?);
        }
    }
    for required in ["Cargo.toml", "Cargo.lock"] {
        if !files.contains_key(required) {
            return Err(ManifestError::Invalid(format!(
                "untracked required file {required}"
            )));
        }
    }
    for (dir, included) in &packages {
        if *included {
            let manifest = dir.join("Cargo.toml");
            if !manifest
                .to_str()
                .is_some_and(|path| files.contains_key(path))
            {
                return Err(ManifestError::Invalid(format!(
                    "untracked package manifest {}",
                    manifest.display()
                )));
            }
        }
    }

    let status = command(
        &root,
        "git",
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--no-renames",
            "--untracked-files=all",
        ],
    )?;
    let toolchain = command(&root, "rustc", &["--version", "--verbose"])?;
    Ok(CodeManifest {
        schema_version: 1,
        dirty: status.split_terminator('\0').any(|entry| {
            entry
                .get(3..)
                .is_some_and(|path| source_file(Path::new(path), &packages))
        }),
        toolchain: toolchain.trim().into(),
        files,
    })
}

pub fn digest(manifest: &CodeManifest) -> Result<String, serde_json::Error> {
    serde_json::to_vec(manifest).map(|bytes| sha256_hex(&bytes))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Staleness {
    Fresh,
    Stale { changed: Vec<String> },
}

pub fn staleness(stored: &CodeManifest, current: &CodeManifest) -> Staleness {
    if stored == current {
        return Staleness::Fresh;
    }
    let paths: BTreeSet<_> = stored.files.keys().chain(current.files.keys()).collect();
    Staleness::Stale {
        changed: paths
            .into_iter()
            .filter(|path| stored.files.get(*path) != current.files.get(*path))
            .cloned()
            .collect(),
    }
}

pub const BUILD_MANIFEST_SHA256: &str = env!("GLITCH_BUILD_MANIFEST_SHA256");
const BUILD_MANIFEST: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/build-manifest.json"));
const BUILD_SOURCE: &[&[u8]] = include!(concat!(env!("OUT_DIR"), "/build-source.rs"));

pub(crate) fn freeze_build(artifacts: &ArtifactStore) -> Result<String, glitch_store::Error> {
    let mut bytes = Vec::new();
    for compressed in BUILD_SOURCE {
        bytes.clear();
        DeflateDecoder::new(*compressed).read_to_end(&mut bytes)?;
        artifacts.put(&bytes)?;
    }
    artifacts.put(BUILD_MANIFEST)
}
