#![allow(clippy::unwrap_used)]

use super::*;
use crate::{Cell, declare_study};
use serde_json::json;

const SHA: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

#[test]
fn pending_export_preserves_the_denominator_and_escapes_text() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("registry.sqlite3");
    let registry = Registry::open_rw(&path).unwrap();
    let cell = Cell {
        id: "<script>`|".into(),
        dataset: serde_json::from_value(json!({
            "id": "test", "content_sha256": SHA, "provenance_sha256": SHA,
            "coverage_start_ms": 10, "coverage_end_ms": 20,
        }))
        .unwrap(),
        config: json!({"undisplayed": "private-config-value"}),
    };
    let id = declare_study(&registry, 1, SHA, &[cell]).unwrap();
    drop(registry);
    let html = dir.path().join("report.html");
    let md = dir.path().join("report.md");
    let args = [
        id.to_string(),
        "--registry".into(),
        path.to_str().unwrap().into(),
        "--html".into(),
        html.to_str().unwrap().into(),
        "--md".into(),
        md.to_str().unwrap().into(),
    ];
    command(&args).unwrap();
    let first = fs::read_to_string(&html).unwrap();
    let markdown = fs::read_to_string(&md).unwrap();
    assert!(first.contains("STALE + EXPLORATORY"));
    assert!(first.contains("INCOMPLETE"));
    assert!(first.contains("1 declared / 0 completed"));
    assert!(first.contains("1 pending"));
    assert!(first.contains("&lt;script&gt;"));
    assert!(!first.contains("<script>"));
    assert!(markdown.contains("&#60;script&#62;&#96;&#124;"));
    assert!(!first.contains("private-config-value"));
    assert!(!markdown.contains("private-config-value"));
    assert!(command(&args).is_err());
    fs::remove_file(&html).unwrap();
    fs::remove_file(&md).unwrap();
    command(&args).unwrap();
    assert_eq!(fs::read_to_string(html).unwrap(), first);
    assert_eq!(fs::read_to_string(md).unwrap(), markdown);
    assert_eq!(
        glitch_canon::sha256_hex(first.as_bytes()),
        "ddf37209783731af37ed73b7b4b1e279e531740355ff09bd2ba083dfac7516ba"
    );
}

#[test]
fn rejects_a_run_without_a_supported_declaration() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("registry.sqlite3");
    let registry = Registry::open_rw(&path).unwrap();
    let row = registry
        .append(Table::Runs, 1, &json!({"summary": "legacy"}))
        .unwrap();
    drop(registry);
    let output = dir.path().join("report.html");
    assert!(
        command(&[
            row.to_string(),
            "--registry".into(),
            path.to_str().unwrap().into(),
            "--html".into(),
            output.to_str().unwrap().into(),
        ])
        .is_err()
    );
    assert!(!output.exists());
}

#[test]
fn unavailable_outcomes_are_counted_and_reasons_are_retained() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = dir.path().join("mock");
    crate::seed_mock::seed(&fixture).unwrap();
    let run = Run::open(&fixture.join(crate::seed_mock::REGISTRY), 1, None).unwrap();
    let html = run.render(Format::Html).unwrap();
    assert!(html.contains("2 declared / 1 completed"));
    assert!(html.contains("1 unavailable"));
    assert!(html.contains("0 pending"));
    assert!(html.contains("Synthetic depth archive omitted for this candidate"));
    assert!(!html.contains("INCOMPLETE"));
}

#[test]
fn report_enforces_the_output_budget_in_both_formats() {
    for format in [Format::Html, Format::Markdown] {
        let mut report = Report {
            format,
            body: String::new(),
        };
        assert!(report.line(&"x".repeat(MAX_BYTES)).is_err());
        assert!(report.body.len() <= MAX_BYTES);
    }
}

#[test]
fn versioned_costs_preserve_exact_decimals_and_reject_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = dir.path().join("mock");
    crate::seed_mock::seed(&fixture).unwrap();
    let mut run = Run::open(&fixture.join(crate::seed_mock::REGISTRY), 1, None).unwrap();
    let amount = "0.123456789012345678901234567890";
    let provider = json!({"name": "fixture", "version": 1});
    let mut metrics = json!({
        "period_returns_provider": provider,
        "period_returns": [],
        "metrics": [{
            "provider": provider,
            "metric": {"name": "Fees", "value": amount, "kind": "decimal", "unit": "USDC",
                       "interval": null, "descriptive_only": true}
        }],
    });
    let outcome = |report| Outcome::Completed {
        metrics: [("engine_metrics_v1".into(), report)].into(),
    };
    run.outcomes = vec![outcome(metrics.clone())];
    let html = run.render(Format::Html).unwrap();
    assert!(html.contains(&format!("Fees: {amount} USDC")));
    metrics
        .as_object_mut()
        .unwrap()
        .insert("unexpected".into(), json!(true));
    run.outcomes = vec![outcome(metrics)];
    assert!(matches!(run.render(Format::Html), Err(Error::Json(_))));
}
