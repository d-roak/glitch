#![allow(clippy::indexing_slicing, clippy::unwrap_used)]

use super::*;
use std::fs;

const HASH: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

fn record(id: &str) -> DatasetRecord {
    serde_json::from_value(serde_json::json!({
        "id": id, "content_sha256": HASH, "provenance_sha256": HASH,
        "coverage_start_ms": 10, "coverage_end_ms": 20
    }))
    .unwrap()
}

#[test]
fn rejects_bad_inputs_without_reserving_an_id() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let provenance = dir.path().join("provenance");
    fs::write(&provenance, b"abc").unwrap();
    let mut catalog = DatasetCatalog::default();
    assert!(matches!(
        catalog.register(record("btc"), &data, &provenance),
        Err(CatalogError::MissingFile(_))
    ));
    fs::write(&data, b"wrong bytes").unwrap();
    assert!(matches!(
        catalog.register(record("btc"), &data, &provenance),
        Err(CatalogError::HashMismatch { .. })
    ));
    fs::write(&data, b"abc").unwrap();
    fs::write(&provenance, b"wrong bytes").unwrap();
    assert!(matches!(
        catalog.register(record("btc"), &data, &provenance),
        Err(CatalogError::HashMismatch { .. })
    ));
    fs::write(&provenance, b"abc").unwrap();
    catalog.register(record("btc"), &data, &provenance).unwrap();
    assert!(matches!(
        catalog.register(record("btc"), &data, &provenance),
        Err(CatalogError::DuplicateId(_))
    ));
    assert!(matches!(
        catalog.register(record("eth"), dir.path(), &provenance),
        Err(CatalogError::NotRegularFile(_))
    ));
}

#[test]
fn snapshots_are_order_independent_and_survive_catalog_growth() {
    let data = tempfile::NamedTempFile::new().unwrap();
    fs::write(data.path(), b"abc").unwrap();
    let mut catalog = DatasetCatalog::default();
    for id in ["eth", "btc"] {
        catalog
            .register(record(id), data.path(), data.path())
            .unwrap();
    }

    let snapshot = catalog.snapshot(["eth", "btc"]).unwrap();
    assert_eq!(
        snapshot.sha256(),
        catalog.snapshot(["btc", "eth"]).unwrap().sha256()
    );
    assert_eq!(snapshot.records()[0].id(), "btc");
    let hash = snapshot.sha256();
    assert_ne!(hash, catalog.snapshot(["eth"]).unwrap().sha256());
    assert!(matches!(
        catalog.snapshot(["missing"]),
        Err(CatalogError::UnknownId(_))
    ));
    assert!(matches!(
        catalog.snapshot(["btc", "btc"]),
        Err(CatalogError::DuplicateId(_))
    ));
    assert!(matches!(
        catalog.snapshot([]),
        Err(CatalogError::EmptySnapshot)
    ));

    catalog
        .register(record("sol"), data.path(), data.path())
        .unwrap();
    fs::write(data.path(), b"replaced").unwrap();
    assert_eq!(snapshot.records().len(), 2);
    assert_eq!(snapshot.sha256(), hash);
    assert!(matches!(
        catalog.verify("btc", data.path(), data.path()),
        Err(CatalogError::HashMismatch { .. })
    ));
}

#[test]
fn rejects_unknown_fields_and_invalid_metadata() {
    let valid = serde_json::to_value(record("btc")).unwrap();
    let mut extra = valid.clone();
    extra["live_eligible"] = true.into();
    assert!(serde_json::from_value::<DatasetRecord>(extra).is_err());
    let dir = tempfile::tempdir().unwrap();
    for (field, invalid) in [
        ("id", "".into()),
        ("content_sha256", "abc".into()),
        ("provenance_sha256", HASH.to_uppercase().into()),
        ("coverage_start_ms", (-1).into()),
        ("coverage_end_ms", 10.into()),
    ] {
        let mut metadata = valid.clone();
        metadata[field] = invalid;
        let result = serde_json::from_value::<DatasetRecord>(metadata);
        assert!(result.is_err(), "{field} accepted invalid metadata");
    }
    assert!(matches!(
        DatasetCatalog::default().verify("btc", dir.path(), dir.path()),
        Err(CatalogError::UnknownId(_))
    ));
}

#[test]
fn matches_python_hashlib_for_provenance_and_canonical_snapshot() {
    // Oracle: hashlib.sha256 over the checked-in bytes and over Python
    // json.dumps(manifest, sort_keys=True, separators=(",", ":")).encode().
    let provenance = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/experiments/ticks-001-provenance.json");
    verify_file(
        &provenance,
        "6a39fce6248d396b429a9074d8dc9120e9e7f3cfdd05abb0d9f2c7fa3f2590d8",
    )
    .unwrap();

    let data = tempfile::NamedTempFile::new().unwrap();
    fs::write(data.path(), b"abc").unwrap();
    let mut catalog = DatasetCatalog::default();
    catalog
        .register(record("btc"), data.path(), data.path())
        .unwrap();
    assert_eq!(
        catalog.snapshot(["btc"]).unwrap().sha256(),
        "b11965b322b6f45dae59f3dc85ad75f46a5ae79947ede6a36e1989b97cc2f685"
    );
}
