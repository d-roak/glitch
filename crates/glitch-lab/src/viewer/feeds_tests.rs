#![allow(clippy::unwrap_used)]

use super::*;

const HOST: &str = "127.0.0.1:8080";
const FEEDS: &str = include_str!("fixtures/feeds.json");
const JOBS: &str = include_str!("fixtures/jobs.json");

fn request(viewer: &Viewer, method: &str, path: &str) -> String {
    let request = format!("{method} {path} HTTP/1.1\r\nHost: {HOST}\r\n\r\n");
    let mut output = Vec::new();
    viewer
        .respond(request.as_bytes(), HOST, &mut output)
        .unwrap();
    String::from_utf8(output).unwrap()
}

#[test]
fn built_in_demo_renders_the_golden_feed_table_without_a_backend() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("registry.db");
    drop(Registry::open_rw(&db).unwrap());
    let viewer = Viewer::open(&db, None, None).unwrap();
    let html = request(&viewer, "GET", "/feeds");
    assert!(html.starts_with("HTTP/1.1 200"));
    assert!(!html.contains("connect-src 'self'"));
    for label in [
        "DEMO DATA",
        "completed",
        "syncing 80 %",
        "partial",
        "not synced",
        "failed",
        "no fetcher",
        "retention-limited",
        "STALE",
        "live",
        "lagging",
        "stalled",
        "Stalled feeds",
        "Timestamp ahead of backend clock",
        "12:00:00 UTC",
        "4 s ago",
        "1820 ms / 2420 ms",
        "Public recording has no historical fetcher.",
    ] {
        assert!(html.contains(label), "missing {label}");
    }
    let table = html
        .split_once("<table>")
        .unwrap()
        .1
        .split_once("</table>")
        .unwrap()
        .0;
    if let Some(output) = std::env::var_os("GLITCH_LAB_VIEWER_TEST_EXPORT") {
        let path = Path::new(&output);
        fs::write(
            path.join("feeds.html"),
            html.split_once("\r\n\r\n").unwrap().1,
        )
        .unwrap();
        fs::write(path.join("feeds-table.html"), table).unwrap();
    }
    let css = include_str!("style.css");
    assert!(css.contains("color-scheme: dark;"));
    assert!(!css.contains("prefers-color-scheme"));
    assert!(css.contains("--sidebar-primary: oklch(0.922 0 0);"));
    assert!(css.contains("progress::-webkit-progress-value { background: var(--primary); }"));
    assert_eq!(table, include_str!("fixtures/feeds-table.html").trim_end());

    let filtered = request(
        &viewer,
        "GET",
        "/feeds?venue=Binance&instrument=ETHUSDT&interval=5m&status=syncing",
    );
    assert!(filtered.contains("data-sync=\"eth-5m\""));
    assert!(!filtered.contains("data-sync=\"btc-5m\""));
    let limited = request(&viewer, "GET", "/feeds?status=retention-limited");
    assert!(limited.contains("Public recording has no historical fetcher."));
    assert!(!limited.contains("data-sync=\"eth-5m\""));

    for (query, period) in [
        ("preset=ytd", "ytd"),
        ("preset=all", "all"),
        ("from=2024-02-29&to=2024-04-01", "2024-02-29..2024-04-01"),
        ("preset=month&month=2026-09", "2026-09"),
    ] {
        let page = request(&viewer, "GET", &format!("/feeds?{query}"));
        assert!(page.contains(&format!("data-period=\"{period}\"")));
    }
    assert!(
        request(&viewer, "GET", "/feeds?from=2026-02-29&to=2026-03-01").starts_with("HTTP/1.1 400")
    );
    assert!(request(&viewer, "POST", "/api/feeds/eth-5m/sync").starts_with("HTTP/1.1 405"));
}

#[test]
fn live_reader_reports_errors_and_escapes_external_fields() {
    let html = render_feed_dashboard("/feeds", &|target: &str| match target {
        "/api/feeds?period=30d" => Ok(Some(
            FEEDS
                .replace("Vision archive", "<img src=x>")
                .replace("Binance", "\\\" onfocus=\\\"x"),
        )),
        "/api/jobs" => Ok(Some(JOBS.into())),
        "/api/health" => Err("<health unavailable>".into()),
        _ => Ok(None),
    })
    .unwrap()
    .unwrap();
    assert!(!html.contains("DEMO DATA"));
    assert!(html.contains("Health unavailable. &lt;health unavailable&gt;"));
    assert!(html.contains("&lt;img src=x&gt;"));
    assert!(html.contains("&quot; onfocus=&quot;x"));
    assert!(!html.contains("<img src=x>"));
}

#[test]
fn sync_payload_uses_selected_period_and_the_demo_path_skips_network() {
    let source = include_str!("feeds.js");
    let (demo, network) = source.split_once("if (mutating) return;").unwrap();
    assert!(demo.contains("if (demo)"));
    assert!(demo.contains("Demo job queued"));
    assert!(network.contains("/api/feeds/${encodeURIComponent(sync)}/sync"));
    assert!(network.contains("method: \"POST\""));
    assert!(network.contains("\"Content-Type\": \"application/json\""));
    assert!(network.contains("JSON.stringify({ period })"));
    assert!(network.contains("job_id: jobId"));
}
