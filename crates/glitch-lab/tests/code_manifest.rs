#![allow(clippy::unwrap_used)]

use glitch_lab::code_manifest::{Staleness, collect_rust, digest, staleness};
use std::{fs, path::Path, process::Command};

fn git(root: &Path, args: &[&str]) {
    assert!(
        Command::new("git")
            .current_dir(root)
            .args(args)
            .status()
            .unwrap()
            .success()
    );
}

fn workspace(root: &Path) {
    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nmembers = ['app', 'bridge', 'dep', 'other']\nresolver = '3'\n",
    )
    .unwrap();
    for name in ["app", "bridge", "dep", "other"] {
        fs::create_dir_all(root.join(name).join("src")).unwrap();
        let mut package =
            format!("[package]\nname = '{name}'\nversion = '0.1.0'\nedition = '2024'\n");
        if name == "app" {
            package.push_str("[dependencies]\nbridge = { path = '../bridge' }\n");
        }
        if name == "bridge" {
            package.push_str("[dependencies]\ndep = { path = '../dep' }\n");
        }
        fs::write(root.join(name).join("Cargo.toml"), package).unwrap();
        fs::write(root.join(name).join("src/lib.rs"), b"// fixture\r\n").unwrap();
    }
    fs::write(root.join("app/src/old.rs"), "").unwrap();
    assert!(
        Command::new("cargo")
            .current_dir(root)
            .args(["generate-lockfile", "--offline"])
            .status()
            .unwrap()
            .success()
    );
    git(root, &["init", "-q"]);
    git(root, &["add", "."]);
    git(
        root,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-qm",
            "fixture",
        ],
    );
}

#[test]
fn transitively_hashes_checkout_bytes_and_reports_staleness() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    workspace(root);
    let first = collect_rust(root, &["app"]).unwrap();
    assert!(!first.dirty);
    assert_eq!(
        first.files.get("dep/src/lib.rs"),
        Some(&glitch_canon::sha256_hex(b"// fixture\r\n"))
    );
    assert!(first.files.contains_key("Cargo.lock"));
    assert!(!first.files.contains_key("other/src/lib.rs"));
    fs::write(root.join("other/src/lib.rs"), "// unrelated").unwrap();
    assert_eq!(first, collect_rust(root, &["app"]).unwrap());

    fs::write(root.join("dep/src/lib.rs"), "// changed").unwrap();
    let current = collect_rust(root, &["app"]).unwrap();
    assert!(current.dirty);
    assert_ne!(digest(&first).unwrap(), digest(&current).unwrap());
    assert_eq!(
        staleness(&first, &current),
        Staleness::Stale {
            changed: vec!["dep/src/lib.rs".into()]
        }
    );
    assert_eq!(staleness(&first, &first), Staleness::Fresh);
}

#[test]
fn rejects_missing_entry_points_and_oversized_sources() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    workspace(root);
    assert!(collect_rust(root, &[]).is_err());
    assert!(collect_rust(root, &["unknown"]).is_err());
    fs::File::create(root.join("dep/src/lib.rs"))
        .unwrap()
        .set_len(16 * 1024 * 1024 + 1)
        .unwrap();
    assert!(collect_rust(root, &["app"]).is_err());
}

#[test]
fn reports_added_and_removed_paths_and_untracked_source() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    workspace(root);
    let first = collect_rust(root, &["app"]).unwrap();
    fs::write(root.join("dep/src/new.rs"), "").unwrap();
    let untracked = collect_rust(root, &["app"]).unwrap();
    assert!(untracked.dirty);
    assert_eq!(untracked.files, first.files);

    git(root, &["add", "dep/src/new.rs"]);
    git(root, &["rm", "app/src/old.rs"]);
    let current = collect_rust(root, &["app"]).unwrap();
    assert_eq!(
        staleness(&first, &current),
        Staleness::Stale {
            changed: vec!["app/src/old.rs".into(), "dep/src/new.rs".into()],
        }
    );
}

#[cfg(unix)]
#[test]
fn rejects_symlinked_tracked_sources() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    workspace(root);
    let path = root.join("dep/src/lib.rs");
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(root.join("other/src/lib.rs"), path).unwrap();
    assert!(collect_rust(root, &["app"]).is_err());
}
