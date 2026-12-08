#![allow(clippy::expect_used, clippy::indexing_slicing)]

use glitch_data::pm_archive::{Archive, PoolingDeclaration, load};
use serde_json::{Value, json};
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

fn fixture() -> (Value, Value) {
    let condition = format!("0x{}", "a".repeat(64));
    let payload = json!({
        "contracts": [{
            "condition_id": condition, "up_token": "1", "down_token": "2",
            "asset": "BTC", "interval_seconds": 300, "start_ms": 1000, "end_ms": 301000,
            "strike": "65000.123456789012345678", "strike_source": "authoritative",
            "oracle": "chainlink_twap60", "twap_seconds": 60, "up_inclusive": true,
            "tick_size": "0.01", "min_shares": "5", "fee_rate": "0.05", "fee_exponent": 1,
            "rule_hash": "b".repeat(64), "regime": "current"
        }],
        "books": [{
            "kind": "snapshot", "token": "1", "source_ms": 2000, "received_ms": 2010,
            "sequence": {"kind":"sequence","value":4},
            "bids": [{"price":"0.49","size":"7.123456"}],
            "asks": [{"price":"0.51","size":"8"}]
        }, {
            "kind":"gap","token":"1","source_ms":2050,"received_ms":2060
        }],
        "fills": [{
            "tx_hash": format!("0x{}", "c".repeat(64)), "log_index": 1,
            "block_ms": 2100, "token":"1", "price":"0.51", "size":"7.123456",
            "taker_side":"buy", "maker":format!("0x{}", "d".repeat(40)),
            "taker":format!("0x{}", "e".repeat(40)), "match_kind":"direct"
        }],
        "outcomes": [{"condition_id":condition,"side":"up","resolution_ms":301100,
                      "redemption_ms":301200}],
        "twap": [{"asset":"BTC","source_ms":2100,"value_e18":"65000123456789012345678"}]
    });
    let manifest = json!({
        "schema_version":1,"source_url":"https://example.test/fixture","licence":"CC0-1.0",
        "retrieved_on":"2026-12-03","byte_count":0,"sha256":"",
        "coverage":{"start_ms":0,"end_ms":400000},
        "regimes":[
            {"id":"previous","window":{"start_ms":0,"end_ms":1000},
             "twap":"pre_twap","tag":{"kind":"unavailable"}},
            {"id":"current","window":{"start_ms":1000,"end_ms":400000},
             "twap":"prospective","tag":{
                "kind":"documented","maker_fee_rate":"0","fee_rate":"0.05","fee_exponent":1,
                "rebate_schedule_id":"test","settlement_rule":"chainlink_twap60",
                "up_inclusive":true,"taker_delay_ms":150,"exchange_generation":"test",
                "effective_from_ms":1000,"source_urls":["https://example.test/regime"],
                "retrieved_on":"2026-12-03","evidence":"synthetic"
             }}
        ],
        "book_resolution":"coarse",
        "known_gaps":{"kind":"documented","windows":[{"start_ms":2050,"end_ms":2100}]}
    });
    (payload, manifest)
}

fn files(
    payload: &Value,
    mut manifest: Value,
    corrupt: bool,
) -> Result<Archive, glitch_data::pm_archive::Error> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let directory = std::env::temp_dir().join(format!(
        "pm-archive-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&directory).expect("fixture directory");
    let payload_path = directory.join("payload.json");
    let manifest_path = directory.join("manifest.json");
    let bytes = serde_json::to_vec(payload).expect("fixture bytes");
    manifest["byte_count"] = json!(bytes.len());
    manifest["sha256"] = json!(glitch_canon::sha256_hex(&bytes));
    let manifest_bytes = serde_json::to_vec(&manifest).expect("manifest bytes");
    fs::write(
        &payload_path,
        if corrupt {
            b"corrupt".as_slice()
        } else {
            &bytes
        },
    )
    .expect("payload file");
    fs::write(&manifest_path, &manifest_bytes).expect("manifest file");
    let result = load(
        &payload_path,
        &manifest_path,
        &glitch_canon::sha256_hex(&manifest_bytes),
    );
    fs::remove_dir_all(directory).expect("remove fixture files");
    result
}

#[test]
fn round_trips_every_record_and_preserves_exact_values() {
    let (payload, manifest) = fixture();
    let archive = files(&payload, manifest, false).expect("valid fixture");
    assert_eq!(
        serde_json::to_value(archive.records()).expect("encode"),
        payload
    );
    assert_eq!(archive.provenance().regimes.len(), 2);
    assert!(archive.mixed_regimes());
    assert!(archive.require_pooling(None).is_err());
    let partial = serde_json::from_value::<PoolingDeclaration>(
        json!({"regimes":["current"],"covariates":["regime"]}),
    )
    .expect("declaration");
    assert!(archive.require_pooling(Some(&partial)).is_err());
    let declaration = serde_json::from_value::<PoolingDeclaration>(
        json!({"regimes":["previous","current"],"covariates":["regime"]}),
    )
    .expect("declaration");
    assert!(archive.require_pooling(Some(&declaration)).is_ok());
}

#[test]
fn rejects_bad_hash_and_unknown_keys() {
    let (mut payload, mut manifest) = fixture();
    assert!(files(&payload, manifest.clone(), true).is_err());
    manifest["unexpected"] = json!(1);
    assert!(files(&payload, manifest, false).is_err());
    let (_, manifest) = fixture();
    payload["books"][0]["bids"][0]["unexpected"] = json!(1);
    assert!(files(&payload, manifest, false).is_err());
}

#[test]
fn rejects_invalid_observations_and_unverified_strike() {
    for (pointer, value) in [
        ("/contracts/0/strike_source", json!("unavailable")),
        (
            "/contracts/0/strike",
            json!("65000.1234567890123456780000000001"),
        ),
        ("/books/0/received_ms", json!(1999)),
        ("/books/1/source_ms", json!(1999)),
        ("/fills/0/price", json!("0.511")),
        ("/fills/0/taker_side", Value::Null),
        ("/outcomes/0/redemption_ms", json!(301099)),
        ("/twap/0/source_ms", json!(999)),
    ] {
        let (mut payload, manifest) = fixture();
        *payload.pointer_mut(pointer).expect("fixture field") = value;
        assert!(files(&payload, manifest, false).is_err(), "{pointer}");
    }
    let (mut payload, manifest) = fixture();
    let duplicate = payload["fills"][0].clone();
    payload["fills"]
        .as_array_mut()
        .expect("fills")
        .push(duplicate);
    assert!(files(&payload, manifest, false).is_err());
}

#[test]
fn unavailable_timing_stays_explicit() {
    let (mut payload, manifest) = fixture();
    payload["books"][0]["received_ms"] = Value::Null;
    payload["outcomes"][0]["redemption_ms"] = Value::Null;
    let archive = files(&payload, manifest.clone(), false).expect("explicitly unavailable");
    assert_eq!(
        serde_json::to_value(archive.records()).expect("encode"),
        payload
    );
    payload["books"][0]
        .as_object_mut()
        .expect("book")
        .remove("received_ms");
    assert!(files(&payload, manifest, false).is_err());
}

#[test]
fn rejects_uncovered_timing_and_inconsistent_regime_evidence() {
    let (payload, mut manifest) = fixture();
    manifest["regimes"][1]["window"]["start_ms"] = json!(1001);
    assert!(files(&payload, manifest, false).is_err());

    let (payload, mut manifest) = fixture();
    manifest["regimes"][1]["tag"]["fee_rate"] = json!("0.01");
    assert!(files(&payload, manifest, false).is_err());

    let (payload, mut manifest) = fixture();
    manifest["regimes"][1]["twap"] = json!("unavailable");
    assert!(files(&payload, manifest, false).is_err());
}

fn cost_declaration(archive: &Archive) -> Value {
    json!({
        "schema_version": 1,
        "archive_manifest_sha256": archive.manifest_sha256(),
        "condition_id": archive.records().contracts[0].condition_id,
        "regime": "current",
        "expiries_ms": [1000, 300000],
        "half_spread": "0.01",
        "buffer": "0",
        "role": {"kind": "taker"}
    })
}

fn encode(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).expect("fixture JSON")
}

#[test]
fn cost_ledger_keeps_every_cell_and_replays_against_pinned_inputs() {
    use glitch_data::pm_archive::cost_ledger::CostStudy;

    let (payload, manifest) = fixture();
    let archive = files(&payload, manifest, false).expect("archive");
    let bytes = encode(&cost_declaration(&archive));
    let digest = glitch_canon::sha256_hex(&bytes);
    let study = CostStudy::from_json(&archive, &bytes, &digest).expect("study");
    let report = serde_json::to_value(study.evaluate().expect("evaluate")).expect("report");
    assert_eq!(report["declaration_sha256"], digest);
    assert_eq!(report["regime"], "current");
    assert_eq!(report["live_eligible"], false);
    assert_eq!(report["rows"].as_array().expect("rows").len(), 198);
    let row = &report["rows"][94];
    assert_eq!(row["price"], "0.95");
    assert_eq!(row["expiry_ms"], 1000);
    assert_eq!(row["outcome"]["break_even"], "0.95238");
    assert_eq!(row["outcome"]["minimum_calibration_edge"], "0.01238");
    assert_eq!(report["rows"][197]["expiry_ms"], 300000);
    study.verify_report(&encode(&report)).expect("replay");
    let duplicate = format!(
        r#"{{"role":"taker",{}"#,
        String::from_utf8_lossy(&encode(&report)).trim_start_matches('{')
    );
    assert!(study.verify_report(duplicate.as_bytes()).is_err());

    for (field, value) in [
        ("extra", json!(false)),
        ("break_even", json!("0.95")),
        ("fee_per_share", json!(0.00238)),
    ] {
        let mut tampered = report.clone();
        tampered["rows"][94]["outcome"][field] = value;
        assert!(study.verify_report(&encode(&tampered)).is_err(), "{field}");
    }
    let mut missing = report;
    missing["rows"].as_array_mut().expect("rows").pop();
    assert!(study.verify_report(&encode(&missing)).is_err());
}

#[test]
fn cost_study_rejects_unpinned_or_incompatible_declarations() {
    use glitch_data::pm_archive::cost_ledger::CostStudy;

    let (payload, manifest) = fixture();
    let archive = files(&payload, manifest.clone(), false).expect("archive");
    let declaration = cost_declaration(&archive);
    assert!(CostStudy::from_json(&archive, &encode(&declaration), &"0".repeat(64)).is_err());

    for (field, value) in [
        ("archive_manifest_sha256", json!("0".repeat(64))),
        ("condition_id", json!(format!("0x{}", "f".repeat(64)))),
        ("regime", json!("previous")),
        ("regime", json!("")),
        ("buffer", json!(0.01)),
        ("expiries_ms", json!([300001])),
        ("extra", json!(false)),
        (
            "role",
            json!({"kind":"maker_assumption","fee_per_share":"0"}),
        ),
        (
            "role",
            json!({"kind":"maker_assumption","fee_per_share":"0.01","adverse_selection":"0.02"}),
        ),
        ("role", json!({"kind":"taker","adverse_selection":"0.02"})),
    ] {
        let mut invalid = declaration.clone();
        invalid[field] = value;
        let bytes = encode(&invalid);
        assert!(
            CostStudy::from_json(&archive, &bytes, &glitch_canon::sha256_hex(&bytes)).is_err(),
            "{field}"
        );
    }
    let mut maker = declaration;
    maker["role"] =
        json!({"kind":"maker_assumption","fee_per_share":"0","adverse_selection":"0.02"});
    let bytes = encode(&maker);
    let study = CostStudy::from_json(&archive, &bytes, &glitch_canon::sha256_hex(&bytes))
        .expect("maker assumption");
    let report = serde_json::to_value(study.evaluate().expect("evaluate")).expect("report");
    assert_eq!(report["role"], "assumption");
    assert_eq!(report["rows"][98]["outcome"]["break_even"], "1.01");
    assert_eq!(
        report["rows"][98]["outcome"]["positive_edge_possible"],
        false
    );

    let mut charged_manifest = manifest;
    charged_manifest["regimes"][1]["tag"]["maker_fee_rate"] = json!("0.01");
    let charged_archive = files(&payload, charged_manifest, false).expect("archive with maker fee");
    maker["archive_manifest_sha256"] = json!(charged_archive.manifest_sha256());
    let bytes = encode(&maker);
    assert!(
        CostStudy::from_json(&charged_archive, &bytes, &glitch_canon::sha256_hex(&bytes)).is_err()
    );
}

fn fill_ledger_input(payload: &Value) -> Value {
    let fill = &payload["fills"][0];
    let event = |index, time, kind| {
        json!({"tx_hash":fill["tx_hash"],"log_index":index,"block_ms":time,
               "address":fill["maker"],"movement":kind})
    };
    json!({
        "schema_version":1,
        "condition_id":payload["contracts"][0]["condition_id"],
        "movements":[
            event(10, 2000, json!({"kind":"split","shares":"10.123456"})),
            event(11, 2400, json!({"kind":"merge","shares":"1"})),
            event(12, 301200, json!({"kind":"redeem","up_shares":"2","down_shares":"0"}))
        ],
        "prints":[
            {"id":"p1","token":"1","shares":"7.123456","side":"buy",
             "settlement":{"kind":"matched","tx_hash":fill["tx_hash"],"log_index":1}},
            {"id":"p2","token":"1","shares":"2","side":"sell",
             "settlement":{"kind":"matched","tx_hash":fill["tx_hash"],"log_index":2}},
            {"id":"p3","token":"2","shares":"3","side":"buy","settlement":{"kind":"unmatched"}}
        ]
    })
}

fn fill_ledger_fixture() -> (Value, Value) {
    let (mut payload, manifest) = fixture();
    let mut mint = payload["fills"][0].clone();
    mint["log_index"] = json!(2);
    mint["block_ms"] = json!(2200);
    mint["size"] = json!("2");
    mint["match_kind"] = json!("mint");
    let mut merge = mint.clone();
    merge["log_index"] = json!(3);
    merge["block_ms"] = json!(2300);
    merge["size"] = json!("1");
    merge["taker_side"] = json!("sell");
    merge["match_kind"] = json!("merge");
    payload["fills"]
        .as_array_mut()
        .expect("fills")
        .extend([mint, merge]);
    (payload, manifest)
}

fn evaluate_fill_ledger(
    archive: &Archive,
    mut input: Value,
) -> Result<Value, glitch_data::pm_archive::Error> {
    input["archive_manifest_sha256"] = json!(archive.manifest_sha256());
    let bytes = serde_json::to_vec(&input).expect("input bytes");
    let report = glitch_data::pm_archive::fill_ledger::evaluate(
        archive,
        &bytes,
        &glitch_canon::sha256_hex(&bytes),
    )?;
    Ok(serde_json::to_value(report).expect("report JSON"))
}

#[test]
fn fill_ledger_reconciles_roles_and_reports_turnover_and_sign_coverage() {
    let (payload, manifest) = fill_ledger_fixture();
    let archive = files(&payload, manifest, false).expect("valid archive");
    let report = evaluate_fill_ledger(&archive, fill_ledger_input(&payload)).expect("ledger");
    assert_eq!(
        report["accounting"],
        serde_json::from_str::<Value>(include_str!("fixtures/pm-fill-ledger-v1.json"))
            .expect("expected synthetic balances and turnover")
    );
    for (index, route, side, maker_token, maker_side) in [
        (0, "direct", "buy", "1", "sell"),
        (1, "mint", "buy", "2", "buy"),
        (2, "merge", "sell", "2", "sell"),
    ] {
        let row = &report["fills"][index];
        assert_eq!(row["match_kind"], route);
        assert_eq!(row["taker"]["side"], side);
        assert_eq!(row["taker"]["token"], "1");
        assert_eq!(row["maker"]["token"], maker_token);
        assert_eq!(row["maker"]["side"], maker_side);
        assert_eq!(
            row["taker"]["pseudonymous_address"],
            payload["fills"][index]["taker"]
        );
        assert_eq!(
            row["maker"]["pseudonymous_address"],
            payload["fills"][index]["maker"]
        );
    }
    let mut unknown = report;
    unknown["accounting"]["unknown"] = json!(true);
    assert!(
        serde_json::from_value::<glitch_data::pm_archive::fill_ledger::Report>(unknown).is_err()
    );
}

#[test]
fn fill_ledger_rejects_missing_taker_leg_and_ambiguous_evidence() {
    let (mut payload, manifest) = fill_ledger_fixture();
    let archive = files(&payload, manifest.clone(), false).expect("valid archive");
    for (pointer, value) in [
        ("/prints/1/settlement/log_index", json!(1)),
        ("/prints/0/token", json!("2")),
        ("/prints/0/shares", json!("7")),
        ("/movements/0/log_index", json!(1)),
        ("/movements/2/block_ms", json!(300000)),
    ] {
        let mut input = fill_ledger_input(&payload);
        *input.pointer_mut(pointer).expect("input field") = value;
        assert!(evaluate_fill_ledger(&archive, input).is_err(), "{pointer}");
    }
    let mut input = fill_ledger_input(&payload);
    input["prints"][0]["unknown"] = json!(true);
    assert!(evaluate_fill_ledger(&archive, input).is_err());

    payload["fills"][0]
        .as_object_mut()
        .expect("fill")
        .remove("taker_side");
    assert!(files(&payload, manifest, false).is_err());
}

#[test]
fn fill_ledger_nets_self_counterparty_direct_fill_and_rejects_wrong_route() {
    let (mut payload, manifest) = fill_ledger_fixture();
    payload["fills"][0]["maker"] = payload["fills"][0]["taker"].clone();
    let mut input = fill_ledger_input(&payload);
    input["movements"] = json!([]);
    input["prints"] = json!([]);
    let archive = files(&payload, manifest.clone(), false).expect("valid archive");
    let report = evaluate_fill_ledger(&archive, input.clone()).expect("valid ledger");
    assert_eq!(report["accounting"]["positions"][1]["up_delta"], "1");
    assert_eq!(report["accounting"]["sign_accuracy"]["matched_prints"], 0);
    payload["fills"][1]["taker_side"] = json!("sell");
    let archive = files(&payload, manifest, false).expect("valid archive schema");
    assert!(evaluate_fill_ledger(&archive, input).is_err());
}

#[test]
fn cost_summary_groups_ticks_by_expiry_and_exact_decile() {
    use glitch_data::pm_archive::cost_ledger::CostStudy;

    let (payload, manifest) = fixture();
    let archive = files(&payload, manifest, false).expect("archive");
    let mut declaration = cost_declaration(&archive);
    declaration["role"] =
        json!({"kind":"maker_assumption","fee_per_share":"0","adverse_selection":"0.02"});
    let bytes = encode(&declaration);
    let study =
        CostStudy::from_json(&archive, &bytes, &glitch_canon::sha256_hex(&bytes)).expect("study");
    let report = serde_json::to_value(study.summarize().expect("summarize")).expect("report");
    assert_eq!(report["regime"], "current");
    assert_eq!(report["role"], "assumption");
    assert_eq!(report["live_eligible"], false);
    assert_eq!(report["bands"].as_array().expect("bands").len(), 20);
    assert_eq!(report["bands"][0]["ticks"], 9);
    assert_eq!(
        report["bands"][9],
        json!({
            "expiry_ms": 1000,
            "price_from": "0.9",
            "price_to_exclusive": "1",
            "ticks": 10,
            "failed_ticks": 0,
            "impossible_ticks": 2,
            "break_even": {"min": "0.92", "max": "1.01"},
            "minimum_calibration_edge": {"min": "0.01", "max": "0.01"}
        })
    );
    assert_eq!(report["bands"][19]["expiry_ms"], 300000);
    study.verify_summary(&encode(&report)).expect("replay");

    for (field, value) in [
        ("extra", json!(false)),
        ("impossible_ticks", json!(0)),
        ("price_from", json!(0.9)),
    ] {
        let mut tampered = report.clone();
        tampered["bands"][9][field] = value;
        assert!(study.verify_summary(&encode(&tampered)).is_err(), "{field}");
    }
}
