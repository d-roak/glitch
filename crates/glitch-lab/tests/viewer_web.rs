#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::{fs, os::unix::fs::symlink};

use glitch_lab::viewer::serve_command;
use glitch_store::Registry;

#[test]
fn rejects_an_index_symlink_outside_the_web_directory() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("registry.db");
    drop(Registry::open_rw(&db).unwrap());
    let web = dir.path().join("dist");
    fs::create_dir(&web).unwrap();
    let private = dir.path().join("private.html");
    fs::write(&private, "private").unwrap();
    symlink(private, web.join("index.html")).unwrap();
    let args = [
        db.to_str().unwrap().into(),
        "--web-dir".into(),
        web.to_str().unwrap().into(),
    ];
    let error = serve_command(&args, || false).unwrap_err();
    assert!(error.to_string().contains("nonempty index.html"));
}
