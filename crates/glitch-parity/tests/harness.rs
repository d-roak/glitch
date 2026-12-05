#![allow(clippy::unwrap_used)]

use glitch_parity::{FieldKind, ToleranceSpec, assert_bit_exact, load_vectors};
use proptest::prelude::*;
use std::path::Path;

#[test]
fn rejects_one_fee_unit_difference() {
    let mismatch = assert_bit_exact(b"\"0.00001\"", b"\"0.00002\"").unwrap_err();
    insta::assert_snapshot!(mismatch, @"canonical bytes differ at offset 7");
}

#[test]
#[allow(clippy::disallowed_types)]
fn rejects_tolerance_for_money_and_requires_a_function_name() {
    let schema = [
        ("fee", FieldKind::Money),
        ("status", FieldKind::Exact),
        ("residual", FieldKind::Diagnostic),
    ];
    assert!(ToleranceSpec::diagnostic("fee_for", "fee", 1.0, &schema).is_err());
    assert!(ToleranceSpec::diagnostic("solver", "status", 1.0, &schema).is_err());
    assert!(ToleranceSpec::diagnostic("solver", "unclassified", 1.0, &schema).is_err());
    assert!(ToleranceSpec::diagnostic("solver", "residual", f64::NAN, &schema).is_err());
    assert!(ToleranceSpec::diagnostic("", "residual", 1.0, &schema).is_err());
    let spec = ToleranceSpec::diagnostic("solver", "residual", 0.125, &schema).unwrap();
    assert!(spec.matches("solver", "residual", 1.0, 1.125));
    assert!(!spec.matches("other", "residual", 1.0, 1.125));
    assert!(!spec.matches("solver", "fee", 1.0, 1.125));
}

#[test]
fn loads_committed_vectors_and_rejects_bad_schema() {
    assert_eq!(
        load_vectors(Path::new("tests/fixtures/fee.jsonl"))
            .unwrap()
            .len(),
        16
    );
    assert!(load_vectors(Path::new("tests/fixtures/invalid.jsonl")).is_err());
}

proptest! {
    #[test]
    fn exact_comparison_does_not_ignore_a_trailing_byte(bytes in proptest::collection::vec(any::<u8>(), 0..256)) {
        prop_assert!(assert_bit_exact(&bytes, &bytes).is_ok());
        let mut changed = bytes.clone();
        changed.push(0);
        prop_assert!(assert_bit_exact(&changed, &bytes).is_err());
    }
}

fn check_fixture(path: &Path) {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_glitch-parity"))
        .arg(path)
        .arg("serial")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn committed_accounting_vectors_match() {
    check_fixture(Path::new("tests/fixtures/fee.jsonl"));
}

#[test]
#[ignore = "generate 100,000 vectors with just parity"]
fn generated_accounting_vectors_match() -> Result<(), &'static str> {
    let path = std::env::var_os("GLITCH_PARITY_VECTORS").ok_or("run just parity")?;
    assert_eq!(load_vectors(Path::new(&path)).unwrap().len(), 100_000);
    check_fixture(Path::new(&path));
    Ok(())
}
