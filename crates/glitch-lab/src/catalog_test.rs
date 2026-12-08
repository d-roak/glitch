#![allow(clippy::unwrap_used)]

use crate::CatalogError;
use crate::catalog::{Catalog, Error, Kind};
use glitch_store::Registry;
use std::fs;

#[test]
fn registration_survives_reopen_and_deduplicates_content() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("registry.sqlite");
    let data = dir.path().join("candles.json");
    let mirror = dir.path().join("mirror.json");
    let provenance = dir.path().join("origin.json");
    fs::write(&data, b"fixture data\n").unwrap();
    fs::copy(&data, &mirror).unwrap();
    fs::write(&provenance, b"{}\n").unwrap();

    let mut registry = Registry::open_rw(&db).unwrap();
    let entry = Catalog::register(
        &mut registry,
        123,
        Kind::HlCandles,
        &data,
        &provenance,
        10..20,
    )
    .unwrap();
    let id = entry.record().id().to_owned();
    assert_eq!(entry.size(), 13);
    assert!(entry.pre_framework_inspected());
    assert_eq!(entry.record().coverage_ms(), 10..20);
    assert_eq!(entry.gaps(), None);
    drop(registry);

    let mut registry = Registry::open_rw(&db).unwrap();
    let duplicate = Catalog::register(
        &mut registry,
        456,
        Kind::HlCandles,
        &mirror,
        &provenance,
        11..21,
    )
    .unwrap();
    assert_eq!(entry, duplicate);
    assert_eq!(
        registry
            .records(glitch_store::Table::Datasets)
            .unwrap()
            .len(),
        1
    );
    let catalog = Catalog::new(&registry);
    assert_eq!(catalog.coverage(&id).unwrap(), entry);
    let snapshot = catalog.verified_snapshot([id.as_str()]).unwrap();
    assert_eq!(snapshot.records(), &[entry.record().clone()]);
    fs::write(&provenance, b"{ }").unwrap();
    assert!(matches!(
        catalog.verified_snapshot([id.as_str()]),
        Err(Error::Catalog(CatalogError::HashMismatch { path, .. })) if path == provenance
    ));
    fs::write(&provenance, b"{}\n").unwrap();
    fs::write(&data, b"changed!").unwrap();
    assert!(matches!(
        catalog.verified_snapshot([id.as_str()]),
        Err(Error::Catalog(CatalogError::HashMismatch { .. }))
    ));
}

#[test]
fn rejected_registration_leaves_no_record() {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = Registry::open_rw(&dir.path().join("registry.sqlite")).unwrap();
    let data = dir.path().join("data");
    let provenance = dir.path().join("origin");
    fs::write(&data, b"fixture").unwrap();

    assert!(matches!(
        Catalog::register(
            &mut registry,
            123,
            Kind::Synthetic,
            &data,
            &provenance,
            10..20
        ),
        Err(Error::Catalog(CatalogError::MissingFile(_)))
    ));
    fs::write(&provenance, b"{}").unwrap();
    assert!(matches!(
        Catalog::register(
            &mut registry,
            123,
            Kind::Synthetic,
            &data,
            &provenance,
            20..20
        ),
        Err(Error::InvalidCoverage)
    ));
    assert!(
        registry
            .records(glitch_store::Table::Datasets)
            .unwrap()
            .is_empty()
    );
}

use serde_json::{Value, json};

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
            "kind": "snapshot", "token": "1", "source_ms": 2000, "received_ms": 2070,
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

pub(crate) fn pinned_fixture() -> (Vec<u8>, Vec<u8>, String) {
    let (payload, mut manifest) = fixture();
    let bytes = serde_json::to_vec(&payload).unwrap();
    let fields = manifest.as_object_mut().unwrap();
    fields.insert("byte_count".into(), json!(bytes.len()));
    fields.insert("sha256".into(), json!(glitch_canon::sha256_hex(&bytes)));
    let manifest = serde_json::to_vec(&manifest).unwrap();
    let pin = glitch_canon::sha256_hex(&manifest);
    (bytes, manifest, pin)
}

#[test]
fn pm_registration_verifies_and_retains_research_limits() {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = Registry::open_rw(&dir.path().join("registry.sqlite")).unwrap();
    let payload_path = dir.path().join("payload.json");
    let manifest_path = dir.path().join("manifest.json");
    let (bytes, manifest_bytes, pin) = pinned_fixture();
    fs::write(&payload_path, b"tampered").unwrap();
    fs::write(&manifest_path, &manifest_bytes).unwrap();
    assert!(
        Catalog::register_archive(&mut registry, 123, &payload_path, &manifest_path, 1, &pin)
            .is_err()
    );
    assert!(
        registry
            .records(glitch_store::Table::Datasets)
            .unwrap()
            .is_empty()
    );
    fs::write(&payload_path, bytes).unwrap();
    assert!(
        Catalog::register_archive(&mut registry, 123, &payload_path, &manifest_path, 2, &pin)
            .is_err()
    );
    assert!(
        Catalog::register(
            &mut registry,
            123,
            Kind::PmArchive,
            &payload_path,
            &manifest_path,
            0..400000
        )
        .is_err()
    );
    let entry =
        Catalog::register_archive(&mut registry, 123, &payload_path, &manifest_path, 1, &pin)
            .unwrap();
    let catalog = Catalog::new(&registry);
    let entry = catalog.coverage(entry.record().id()).unwrap();
    let metadata = entry.archive().unwrap();
    assert!(metadata.pre_twap());
    assert!(metadata.coarse());
    assert_eq!(metadata.provenance().licence, "CC0-1.0");
    assert_eq!(metadata.families().first().unwrap().contracts, 1);
    assert_eq!(entry.gaps().unwrap().first().unwrap(), &(2050..2100));
    let archive = catalog.open_archive(entry.record().id()).unwrap();
    let fill = archive.records().fills.first().unwrap();
    assert_eq!(fill.price.as_str(), "0.51");
    assert_eq!(fill.size.as_str(), "7.123456");
    assert!(archive.require_pooling(None).is_err());
    assert!(archive.pit_feed(None, false).is_err());
    let declaration =
        serde_json::from_value(json!({"regimes":["current","previous"],"covariates":["regime"]}))
            .unwrap();
    assert!(matches!(
        archive.pit_feed(Some(&declaration), true),
        Err(glitch_data::pm_archive::Error::Unavailable(
            "decision-time book depth"
        ))
    ));
    let feed = archive.pit_feed(Some(&declaration), false).unwrap();
    assert_eq!(
        feed.events()
            .iter()
            .map(|event| event.received_ms)
            .collect::<Vec<_>>(),
        vec![2060, 2070]
    );
    assert_eq!(feed.unavailable_receipts(), 2);
    assert!(matches!(
        metadata.evidence(),
        crate::evidence::DatasetEvidence::PreTwapArchive
    ));
    fs::write(&manifest_path, b"tampered").unwrap();
    assert!(catalog.open_archive(entry.record().id()).is_err());
    let view = crate::evidence::archive_unverified(false, true);
    assert_eq!(view.badge(), crate::evidence::Badge::Exploratory);
    assert_eq!(
        view.reason(),
        "archive predates the current settlement/delay regime"
    );
}
