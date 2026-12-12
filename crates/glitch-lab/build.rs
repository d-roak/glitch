use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::error::Error;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use flate2::{Compression, write::DeflateEncoder};
use glitch_canon::{manifest::BuildManifest, sha256_hex};
use serde::Deserialize;

const MAX_SOURCE_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    manifest_path: PathBuf,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    path: Option<PathBuf>,
    kind: Option<String>,
}

fn command(program: &str, root: &Path, args: &[&str]) -> Result<String, Box<dyn Error>> {
    let output = Command::new(program)
        .current_dir(root)
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "{program} {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        ))
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn watch(path: &Path) {
    println!("cargo:rerun-if-changed={}", path.display());
}

fn collect(
    dir: &Path,
    include: fn(&Path) -> bool,
    files: &mut BTreeSet<PathBuf>,
) -> io::Result<()> {
    watch(dir);
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect(&path, include, files)?;
        } else if include(&path) {
            if !kind.is_file() {
                return Err(io::Error::other(format!(
                    "expected a regular file: {}",
                    path.display()
                )));
            }
            files.insert(path);
        }
    }
    Ok(())
}

fn read_source(root: &Path, path: &Path) -> Result<Vec<u8>, Box<dyn Error>> {
    let relative = path.strip_prefix(root)?;
    let mut entry = root.to_path_buf();
    for component in relative.components() {
        entry.push(component);
        if fs::symlink_metadata(&entry)?.is_symlink() {
            return Err(format!("source path contains a symlink: {}", relative.display()).into());
        }
    }
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() || metadata.len() > MAX_SOURCE_BYTES {
        return Err(format!(
            "expected a regular source file under the size limit: {}",
            relative.display()
        )
        .into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_SOURCE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_SOURCE_BYTES {
        return Err(format!("source exceeds the size limit: {}", relative.display()).into());
    }
    Ok(bytes)
}

fn main() -> Result<(), Box<dyn Error>> {
    let crate_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let root = crate_dir
        .ancestors()
        .nth(2)
        .ok_or("expected crates/glitch-lab inside the workspace")?;
    let out = PathBuf::from(env::var("OUT_DIR")?);
    let metadata: Metadata = serde_json::from_str(&command(
        &env::var("CARGO")?,
        root,
        &[
            "metadata",
            "--locked",
            "--offline",
            "--no-deps",
            "--format-version=1",
        ],
    )?)?;
    let packages: BTreeMap<_, _> = metadata
        .packages
        .iter()
        .map(|package| {
            watch(&package.manifest_path);
            (package.manifest_path.as_path(), package)
        })
        .collect();
    let binding = metadata
        .packages
        .iter()
        .find(|package| package.name == "glitch-py")
        .ok_or("missing glitch-py workspace package")?;
    let mut pending = vec![binding.manifest_path.clone(), crate_dir.join("Cargo.toml")];
    let mut visited = BTreeSet::new();
    let mut files: BTreeSet<_> = ["Cargo.toml", "Cargo.lock"]
        .map(|path| root.join(path))
        .into();
    while let Some(manifest) = pending.pop() {
        if !visited.insert(manifest.clone()) {
            continue;
        }
        let package = packages
            .get(manifest.as_path())
            .ok_or_else(|| format!("expected a workspace package at {}", manifest.display()))?;
        let dir = manifest.parent().ok_or("package manifest has no parent")?;
        files.insert(manifest.clone());
        let build = dir.join("build.rs");
        if build.try_exists()? {
            files.insert(build);
        }
        watch(dir);
        collect(
            &dir.join("src"),
            |path| {
                path.extension()
                    .is_some_and(|ext| ext == "rs" || ext == "json")
            },
            &mut files,
        )?;
        pending.extend(
            package
                .dependencies
                .iter()
                .filter(|dep| dep.kind.as_deref() != Some("dev"))
                .filter_map(|dep| dep.path.as_ref())
                .map(|path| path.join("Cargo.toml")),
        );
    }

    let checkout_python = root.join("python");
    let python = if checkout_python.is_dir() {
        checkout_python.as_path()
    } else {
        root
    };
    let package = python.join("src/glitch");
    let mut python_files = BTreeSet::from([package.join("__init__.py")]);
    for library in ["techniques", "lab"] {
        collect(
            &package.join(library),
            |path| {
                path.extension().is_some_and(|ext| ext == "py")
                    && path
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .is_some_and(|stem| !stem.ends_with("_test") && !stem.starts_with("test_"))
            },
            &mut python_files,
        )?;
    }

    let rust_files = files.iter().map(|path| (Path::new(""), root, path));
    let python_files = python_files
        .iter()
        .map(|path| (Path::new("python"), python, path));
    let mut hashes = BTreeMap::new();
    let mut includes = String::from("&[\n");
    for (index, (prefix, source_root, path)) in rust_files.chain(python_files).enumerate() {
        watch(path);
        let canonical = prefix.join(path.strip_prefix(source_root)?);
        let name = canonical.to_str().ok_or("expected a UTF-8 source path")?;
        let name = name.replace(std::path::MAIN_SEPARATOR, "/");
        let bytes = read_source(root, path)?;
        hashes.insert(name, sha256_hex(&bytes));
        let snapshot = format!("source-{index}");
        let mut compressed = DeflateEncoder::new(
            fs::File::create(out.join(&snapshot))?,
            Compression::default(),
        );
        compressed.write_all(&bytes)?;
        compressed.finish()?;
        includes.push_str(&format!("include_bytes!({snapshot:?}),\n"));
    }
    includes.push_str("]\n");
    let toolchain = command(&env::var("RUSTC")?, root, &["--version", "--verbose"])?;
    let manifest = serde_json::to_vec(&BuildManifest {
        schema_version: 1,
        toolchain: toolchain.trim().into(),
        files: hashes,
    })?;
    println!(
        "cargo:rustc-env=GLITCH_BUILD_MANIFEST_SHA256={}",
        sha256_hex(&manifest)
    );
    fs::write(out.join("build-manifest.json"), manifest)?;
    fs::write(out.join("build-source.rs"), includes)?;
    Ok(())
}
