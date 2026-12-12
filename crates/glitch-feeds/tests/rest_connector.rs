use std::{
    io::Write,
    process::{Command, Stdio},
};

use serde_json::{Value, json};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const BIN: &str = env!("CARGO_BIN_EXE_glitch-feeds");

#[test]
fn schema_example_previews_a_wire_fixture() -> Result {
    let output = Command::new(BIN).arg("rest-connector-schema").output()?;
    assert!(output.status.success());
    let schema: Value = serde_json::from_slice(&output.stdout)?;
    let example = schema
        .pointer("/examples/0")
        .ok_or("missing schema example")?;

    let output = preview_fixture(example)?;
    assert!(output.status.success());
    let sample: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(
        sample,
        json!({"mock": true, "rows": [{
            "start_ms": 1704067200000_i64, "end_ms": 1704070800000_i64,
            "open": "42", "high": "44", "low": "41", "close": "43", "volume": "5"
        }]})
    );
    Ok(())
}

#[test]
fn schema_command_rejects_arguments() -> Result {
    let output = Command::new(BIN)
        .args(["rest-connector-schema", "--public"])
        .output()?;
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    Ok(())
}

#[test]
fn preview_rejects_managed_registry_fields() -> Result {
    let output = Command::new(BIN).arg("rest-connector-schema").output()?;
    assert!(output.status.success());
    let schema: Value = serde_json::from_slice(&output.stdout)?;
    let mut definition = schema
        .pointer("/examples/0")
        .and_then(Value::as_object)
        .ok_or("missing schema example")?
        .clone();
    definition.insert("terms_acceptance".into(), Value::Null);

    let output = preview_fixture(&definition)?;
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    Ok(())
}

fn preview_fixture(definition: &impl serde::Serialize) -> Result<std::process::Output> {
    let mut fixture = tempfile::NamedTempFile::new()?;
    write!(
        fixture,
        "{}",
        json!({"candles": [{
            "start_ms": 1704067200000_i64, "open": "42", "high": "44",
            "low": "41", "close": "43", "volume": "5"
        }]})
    )?;

    let mut preview = Command::new(BIN)
        .args(["test-rest-endpoint", "--fixture"])
        .arg(fixture.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    serde_json::to_writer(
        preview.stdin.take().ok_or("missing preview stdin")?,
        definition,
    )?;
    Ok(preview.wait_with_output()?)
}
