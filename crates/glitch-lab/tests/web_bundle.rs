#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::fs;

#[path = "../src/viewer/web.rs"]
mod web;

#[test]
fn web_bundle_never_serves_symlink_targets() {
    let dir = tempfile::tempdir().unwrap();
    let web = dir.path().join("dist");
    let other = dir.path().join("outside");
    fs::create_dir(&web).unwrap();
    fs::create_dir(&other).unwrap();
    fs::write(other.join("index.html"), "<main>Outside</main>").unwrap();
    fs::write(other.join("file.js"), "console.log('outside')").unwrap();
    std::os::unix::fs::symlink(other.join("index.html"), web.join("index.html")).unwrap();
    assert!(web::WebBundle::load(&web).is_err());
    fs::remove_file(web.join("index.html")).unwrap();
    fs::write(web.join("index.html"), "<main>Dashboard</main>").unwrap();
    std::os::unix::fs::symlink(&other, web.join("assets")).unwrap();
    std::os::unix::fs::symlink(other.join("file.js"), web.join("favicon.svg")).unwrap();
    let bundle = web::WebBundle::load(&web).unwrap();
    let index = bundle.get("/").unwrap();
    assert_eq!(index.body, b"<main>Dashboard</main>");
    assert_eq!(index.content_type, "text/html; charset=utf-8");
    assert_eq!(index.cache_control, "no-store");
    for path in ["/assets/file.js", "/favicon.svg"] {
        assert!(bundle.get(path).is_none());
    }
}
