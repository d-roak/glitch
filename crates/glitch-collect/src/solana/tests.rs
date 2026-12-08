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
            round_trip_ms: 0,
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
                round_trip_ms: 0,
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
            round_trip_ms: 0,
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

#[test]
fn discovery_replays_only_recent_pairs_bound_to_profile_mints() -> Result<(), Error> {
    let mint = "So11111111111111111111111111111111111111112";
    let quote = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
    let profiles = serde_json::to_vec(&json!([
        {"chainId": "ethereum", "tokenAddress": quote},
        {"chainId": "solana", "tokenAddress": mint},
        {"chainId": "solana", "tokenAddress": mint}
    ]))?;
    let mints = discovery::profile_mints(&profiles)?;
    assert_eq!(mints, [mint]);
    let row = |chain: &str, address: &str, base: &str, created: u64| {
        json!({
            "chainId": chain, "pairAddress": address, "pairCreatedAt": created,
            "baseToken": {"address": base}, "quoteToken": {"address": quote}
        })
    };
    let pairs = serde_json::to_vec(&json!([
        row("solana", POOL, mint, 89_000_000),
        row("solana", POOL, mint, 89_000_000),
        row("solana", mint, mint, 90_000_001),
        row("solana", mint, mint, 1),
        row("solana", mint, quote, 89_000_001),
        row("ethereum", mint, mint, 89_000_002)
    ]))?;
    assert_eq!(discovery::select_pairs(&pairs, &mints, 90_000_000)?, [POOL]);
    assert!(discovery::profile_mints(br#"{"unexpected":[]}"#).is_err());
    assert!(discovery::select_pairs(br#"{"unexpected":[]}"#, &mints, 90_000_000).is_err());
    Ok(())
}

#[test]
fn discovery_and_snapshots_use_the_same_budget_and_archive() -> Result<(), Error> {
    let directory = tempfile::tempdir()?;
    let output = directory.path().join("archive");
    let pacer = crate::pacing::Pacer::at(directory.path().join("pacing.json"));
    let mint = "So11111111111111111111111111111111111111112";
    let mut urls = Vec::new();
    let result = capture_with(&output, &[], 3, |url, scope, _| {
        pacer.admit(1, scope)?;
        urls.push(url.to_owned());
        let now = epoch_ms()?;
        let (status, body) = match urls.len() {
            1 => (200, json!([{"chainId": "solana", "tokenAddress": mint}])),
            2 => (
                200,
                json!([{
                    "chainId": "solana", "pairAddress": POOL, "pairCreatedAt": now,
                    "baseToken": {"address": mint}
                }]),
            ),
            _ => (429, json!({})),
        };
        Ok(RawResponse {
            status,
            bytes: serde_json::to_vec(&body)?,
            received_ms: now,
            round_trip_ms: 0,
        })
    });
    assert!(matches!(result, Err(Error::RateLimited)));
    assert_eq!(
        urls,
        [
            discovery::PROFILES.to_owned(),
            format!("{}/{mint}", discovery::TOKENS),
            format!("{ROOT}/{POOL}"),
        ]
    );
    let manifest = decode(&fs::read(output.join("manifest.json"))?)?;
    assert_eq!(
        manifest.pointer("/files/0/kind"),
        Some(&json!("token_profiles"))
    );
    assert_eq!(
        manifest.pointer("/files/1/kind"),
        Some(&json!("token_pairs"))
    );
    assert_eq!(
        manifest.pointer("/files/2/kind"),
        Some(&json!("pair_lookup"))
    );
    assert_eq!(manifest.get("pools"), Some(&json!([POOL])));
    assert_eq!(manifest.get("attempts"), Some(&json!(3)));
    assert_eq!(manifest.get("live_eligible"), Some(&json!(false)));
    Ok(())
}

#[test]
fn discovery_stops_on_the_first_rate_limit() -> Result<(), Error> {
    let directory = tempfile::tempdir()?;
    let output = directory.path().join("archive");
    let pacer = crate::pacing::Pacer::at(directory.path().join("pacing.json"));
    let mut calls = 0;
    let result = capture_with(&output, &[], 10, |url, scope, _| {
        assert_eq!(url, discovery::PROFILES);
        pacer.admit(4, scope)?;
        calls += 1;
        Ok(RawResponse {
            status: 429,
            bytes: Vec::new(),
            received_ms: epoch_ms()?,
            round_trip_ms: 0,
        })
    });
    assert!(matches!(result, Err(Error::RateLimited)));
    assert_eq!(calls, 1);
    let manifest = decode(&fs::read(output.join("manifest.json"))?)?;
    assert_eq!(
        manifest.pointer("/events/0/phase"),
        Some(&json!("discovery"))
    );
    assert_eq!(manifest.pointer("/files/0/status"), Some(&json!(429)));
    assert_eq!(manifest.get("attempts"), Some(&json!(1)));
    assert_eq!(manifest.get("status"), Some(&json!("stopped")));
    Ok(())
}
