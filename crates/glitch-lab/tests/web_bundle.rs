#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::fs;

use glitch_web::WebBundle;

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
    assert!(WebBundle::load(&web).is_err());
    fs::remove_file(web.join("index.html")).unwrap();
    fs::write(web.join("index.html"), "<main>Dashboard</main>").unwrap();
    std::os::unix::fs::symlink(&other, web.join("assets")).unwrap();
    std::os::unix::fs::symlink(other.join("file.js"), web.join("favicon.svg")).unwrap();
    std::os::unix::fs::symlink(&other, web.join("docs")).unwrap();
    let bundle = WebBundle::load(&web).unwrap();
    assert!(bundle.get("/docs").is_none());
    assert!(bundle.get("/docs/index.html").is_none());
    fs::remove_file(web.join("docs")).unwrap();
    fs::create_dir(web.join("docs")).unwrap();
    fs::write(web.join("docs/index.html"), "<main>Guide</main>").unwrap();
    std::os::unix::fs::symlink(&other, web.join("docs/nested")).unwrap();
    std::os::unix::fs::symlink(other.join("file.js"), web.join("docs/linked.js")).unwrap();
    let bundle = WebBundle::load(&web).unwrap();
    let index = bundle.get("/").unwrap();
    assert_eq!(index.body, b"<main>Dashboard</main>");
    assert_eq!(index.content_type, "text/html; charset=utf-8");
    assert_eq!(index.cache_control, "no-store");
    assert_eq!(bundle.get("/docs").unwrap().body, b"<main>Guide</main>");
    for path in [
        "/assets/file.js",
        "/favicon.svg",
        "/docs/linked.js",
        "/docs/nested/index.html",
    ] {
        assert!(bundle.get(path).is_none());
    }
}
