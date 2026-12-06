#![allow(clippy::unwrap_used)]

use super::*;
use crate::{Cell, declare_study};
use serde_json::json;

const HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HOST: &str = "127.0.0.1:8080";
const COMPARISON: &[u8] = br#"{"study":"Archive","metric":"Net","sample_unit":"trips","rows":[{"id":"failed","n":0,"score":null,"note":"No data"},{"id":"base","n":30,"score":"-1.08"}]}"#;

fn response(viewer: &Viewer, method: &str, path: &str, host: &str) -> String {
    let request = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\n\r\n");
    let mut output = Vec::new();
    viewer
        .respond(request.as_bytes(), HOST, &mut output)
        .unwrap();
    String::from_utf8(output).unwrap()
}

#[test]
fn routes_use_archive_and_never_mutate_registry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("registry.db");
    let comparison = dir.path().join("comparison.json");
    std::fs::write(&comparison, COMPARISON).unwrap();
    let registry = Registry::open_rw(&path).unwrap();
    let cell = Cell {
        id: "<script>".into(),
        dataset: serde_json::from_value(json!({
            "id": "BTC", "content_sha256": HASH, "provenance_sha256": HASH,
            "coverage_start_ms": 1, "coverage_end_ms": 2
        }))
        .unwrap(),
        config: json!({"cost": "0.001"}),
    };
    let id = declare_study(&registry, 1, HASH, &[cell]).unwrap();
    crate::run_study(
        &registry,
        id,
        HASH,
        &crate::DatasetCatalog::default(),
        &BTreeMap::new(),
        |_| unreachable!("missing dataset must produce an unavailable result"),
    )
    .unwrap();
    drop(registry);
    let mut inspections = crate::evidence::InspectionLedger::open(&path, "owner").unwrap();
    let window = crate::evidence::Window::new("BTC", 10, 20).unwrap();
    inspections.seal(&window, 1).unwrap();
    inspections.unseal(&window, "owner", 2).unwrap();
    assert_eq!(
        inspections.read(&window, 3).unwrap(),
        crate::evidence::Access::Holdout
    );
    drop(inspections);
    let before = std::fs::read(&path).unwrap();
    let viewer = Viewer::open(&path, Some(HASH), Some(&comparison)).unwrap();
    let detail = response(&viewer, "GET", &format!("/run/{id}"), HOST);
    for marker in [
        "200 OK",
        "EXPLORATORY",
        "Trials",
        "Inherited trials",
        "Live eligible: false",
        "&lt;script&gt;",
        "unavailable",
        "0.001",
    ] {
        assert!(detail.contains(marker), "missing {marker}");
    }
    assert!(response(&viewer, "GET", "/", HOST).contains("EXPLORATORY"));
    let ledger = response(&viewer, "GET", "/ledger", HOST);
    assert!(ledger.contains("Inspection ledger"));
    assert!(ledger.contains("holdout"));
    assert!(!detail.contains("PROSPECTIVE"));
    let expected = tearsheet::html(&Comparison::from_json(COMPARISON).unwrap());
    assert!(response(&viewer, "GET", "/compare", HOST).ends_with(&expected));
    for method in ["POST", "PUT", "DELETE", "HEAD"] {
        assert!(response(&viewer, method, "/", HOST).starts_with("HTTP/1.1 405"));
    }
    assert!(response(&viewer, "GET", "/", "other.example").starts_with("HTTP/1.1 403"));
    for path in [
        "/run/999",
        "/../ledger",
        "/%2e%2e/ledger",
        "/ledger?file=elsewhere",
    ] {
        assert!(response(&viewer, "GET", path, HOST).starts_with("HTTP/1.1 404"));
    }
    let unknown_code = Viewer::open(&path, None, None).unwrap();
    assert!(response(&unknown_code, "GET", "/", HOST).contains("STALE"));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert!(Viewer::open(&dir.path().join("missing.db"), None, None).is_err());
    std::fs::write(dir.path().join("registry.db-wal"), b"unsettled").unwrap();
    assert!(Viewer::open(&path, None, None).is_err());
}

#[test]
fn binds_only_loopback_or_explicit_tailnet_literals() {
    for bind in [
        "127.0.0.1:0",
        "[::1]:8080",
        "100.64.0.1:8080",
        "[fd7a:115c:a1e0::1]:8080",
    ] {
        assert!(parse_bind(bind).is_ok(), "{bind}");
    }
    for bind in [
        "0.0.0.0:8080",
        "[::]:8080",
        "localhost:8080",
        "192.168.1.1:8080",
        "100.128.0.1:8080",
        "[fd7a:115c:a1e1::1]:8080",
    ] {
        assert!(parse_bind(bind).is_err(), "{bind}");
    }
}

#[test]
#[allow(clippy::indexing_slicing)]
fn committed_ibs_study_matches_the_static_tear_sheet() {
    // Use the same committed archive and field mapping as the static console test.
    let archived: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../docs/experiments/ibs-001-results.json"
    ))
    .unwrap();
    let rows = ["base", "stress", "delay"].map(|case| {
        let statistics = &archived[case]["statistics"];
        json!({
            "id": case,
            "n": statistics["trades"],
            "score": statistics["return_pct"],
            "note": format!("Study {}. Previously inspected history.", archived["status"].as_str().unwrap()),
        })
    });
    let bytes = serde_json::to_vec(&json!({
        "study": "Frozen IBS study",
        "metric": "Net return (%)",
        "sample_unit": "daily pairs",
        "rows": rows,
    }))
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let imports = crate::legacy::import(&checkout, dir.path()).unwrap();
    let ibs = imports
        .iter()
        .find(|row| row["run"]["study_id"] == "ibs-001")
        .unwrap();
    let id = ibs["id"].as_i64().unwrap();
    let db = dir.path().join("registry.sqlite");
    let comparison = dir.path().join("comparison.json");
    std::fs::write(&comparison, &bytes).unwrap();
    let viewer = Viewer::open(&db, None, Some(&comparison)).unwrap();
    let legacy = response(&viewer, "GET", &format!("/run/{id}"), HOST);
    for marker in [
        "ibs-001",
        "STALE",
        "Trials",
        "freeze_manifest_sha256",
        "Live eligible: false",
    ] {
        assert!(legacy.contains(marker), "missing {marker}");
    }
    let served = response(&viewer, "GET", "/compare", HOST);
    let (_, body) = served.split_once("\r\n\r\n").unwrap();
    assert_eq!(
        body,
        tearsheet::html(&Comparison::from_json(&bytes).unwrap())
    );
    assert_eq!(body.matches("198<svg").count(), 3);
    assert!(body.contains("Study rejected. Previously inspected history."));
}
