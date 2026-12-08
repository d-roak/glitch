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
