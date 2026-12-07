use super::*;
use std::io;

const POOL: &str = "JUPyiwrYJFskUPiHa7hkeR8VUtAeFoSYbKedZNsDvCN";

#[test]
fn empty_lookup_is_provider_absence_but_wrong_identity_is_a_gap() {
    assert_eq!(classify(200, br#"{"pairs":null}"#, POOL), "provider_absent");
    assert_eq!(classify(200, br#"{"pairs":[]}"#, POOL), "provider_absent");
    assert_eq!(classify(404, b"", POOL), "provider_absent");
    assert_eq!(classify(500, b"", POOL), "http_error");
    assert_eq!(
        classify(200, br#"{"pairs":[{}]}"#, POOL),
        "invalid_response"
    );
    assert_eq!(
        classify(200, br#"{"pairs":[],"pairs":null}"#, POOL),
        "invalid_response"
    );
}

#[test]
fn preserves_zero_liquidity_and_requires_all_snapshot_fields() {
    let payload = |liquidity: &str| {
        format!(
            r#"{{"pairs":[{{
        "chainId":"solana","pairAddress":"{POOL}","volume":{{"h24":0}},
        "liquidity":{liquidity}
    }}]}}"#
        )
    };
    assert_eq!(
        classify(
            200,
            payload(r#"{"usd":0,"base":0,"quote":0}"#).as_bytes(),
            POOL
        ),
        "snapshot"
    );
    assert_eq!(
        classify(200, payload(r#"{"usd":0,"base":0}"#).as_bytes(), POOL),
        "missing_snapshot_fields"
    );
}

#[test]
fn never_removes_missing_pools_and_preserves_response_bytes() -> Result<(), Error> {
    let directory = tempfile::tempdir()?;
    let output = directory.path().join("archive");
    let mut archive = Archive::create(&output, &[POOL.to_owned()], 0, 3)?;
    for (slot, raw) in [br#"{"pairs":null}"#.as_slice(), br#"{"pairs":[]}"#]
        .into_iter()
        .enumerate()
    {
        let response = RawResponse {
            status: 200,
            bytes: raw.to_vec(),
            received_ms: slot as u64,
        };
        archive.record(POOL, slot as u64, 0, &response)?;
        let entry = archive
            .manifest
            .files
            .get(slot)
            .ok_or_else(|| io::Error::other("missing fixture row"))?;
        assert_eq!(entry.get("sha256"), Some(&json!(sha256_hex(raw))));
        assert_eq!(entry.get("event"), Some(&json!("provider_absent")));
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::other("missing filename"))?;
        assert_eq!(fs::read(output.join(name))?, raw);
    }
    assert!(Archive::create(&output, &[POOL.to_owned()], 0, 3).is_err());
    Ok(())
}

#[test]
fn fixed_window_and_admission_are_bounded() {
    assert_eq!(SLOTS * CADENCE.as_secs(), 86_400);
    assert!(validate(&[POOL.to_owned()], 864).is_ok());
    assert!(validate(&[], 864).is_err());
    assert!(validate(&[POOL.to_owned(), POOL.to_owned()], 864).is_err());
    assert!(validate(&["../../foo".to_owned()], 864).is_err());
    assert!(validate(&[POOL.to_owned()], 0).is_err());
}

#[test]
fn terminal_responses_leave_a_censored_archive_and_stop_the_cohort() -> Result<(), Error> {
    for (status, reason) in [(429, "rate_limited"), (451, "geo_blocked")] {
        let directory = tempfile::tempdir()?;
        let output = directory.path().join("archive");
        let pools = [
            POOL.to_owned(),
            "So11111111111111111111111111111111111111112".to_owned(),
        ];
        let pacer = crate::pacing::Pacer::at(directory.path().join("pacing.json"));
        let mut calls = 0;
        let result = capture_with(&output, &pools, 10, |url, scope, _| {
            assert_eq!(url, format!("{ROOT}/{POOL}"));
            calls += 1;
            pacer.admit(1, scope)?;
            Ok(RawResponse {
                status,
                bytes: b"fixture".to_vec(),
                received_ms: epoch_ms()?,
            })
        });
        assert!(matches!(
            (status, result),
            (429, Err(Error::RateLimited)) | (451, Err(Error::GeoBlocked))
        ));
        assert_eq!(calls, 1);
        let manifest = decode(&fs::read(output.join("manifest.json"))?)?;
        assert_eq!(manifest.get("status"), Some(&json!("stopped")));
        assert_eq!(manifest.get("attempts"), Some(&json!(1)));
        assert_eq!(manifest.get("stopped_at_slot"), Some(&json!(0)));
        assert_eq!(manifest.pointer("/events/0/reason"), Some(&json!(reason)));
        assert_eq!(manifest.pointer("/files/0/status"), Some(&json!(status)));
    }
    Ok(())
}

#[test]
fn shared_budget_exhaustion_prevents_a_second_http_attempt() -> Result<(), Error> {
    let directory = tempfile::tempdir()?;
    let output = directory.path().join("archive");
    let pools = [
        POOL.to_owned(),
        "So11111111111111111111111111111111111111112".to_owned(),
    ];
    let pacer = crate::pacing::Pacer::at(directory.path().join("pacing.json"));
    let mut attempts = 0;
    let result = capture_with(&output, &pools, 1, |_, scope, _| {
        pacer.admit(1, scope)?;
        attempts += 1;
        Ok(RawResponse {
            status: 200,
            bytes: br#"{"pairs":null}"#.to_vec(),
            received_ms: epoch_ms()?,
        })
    });
    assert!(matches!(result, Err(Error::BudgetExhausted)));
    assert_eq!(attempts, 1);
    let manifest = decode(&fs::read(output.join("manifest.json"))?)?;
    assert_eq!(manifest.get("attempts"), Some(&json!(1)));
    assert_eq!(
        manifest
            .get("files")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(1)
    );
    assert_eq!(manifest.pointer("/events/1/kind"), Some(&json!("gap")));
    assert_eq!(manifest.get("stopped_at_pool"), Some(&json!(pools.last())));
    Ok(())
}
