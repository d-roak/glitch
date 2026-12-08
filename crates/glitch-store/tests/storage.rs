#![allow(clippy::indexing_slicing, clippy::unwrap_used)]

use glitch_store::{ArtifactStore, Error, Registry, Table};
use rusqlite::Connection;
use serde_json::json;
use tempfile::tempdir;

#[test]
fn round_trips_canonical_payload_and_artifact() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("lab #?%.sqlite3");
    let store = ArtifactStore::new(dir.path());
    let hash = store.put(b"abc").unwrap();
    assert_eq!(
        hash,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(store.put(b"abc").unwrap(), hash);
    assert_eq!(store.get(&hash).unwrap(), b"abc");

    let writer = Registry::open_rw(&path).unwrap();
    let id = writer
        .append(Table::Artifacts, 123, &json!({"sha": hash, "size": 3}))
        .unwrap();
    drop(writer);
    let reader = Registry::open_ro(&path).unwrap();
    let row = reader.get(Table::Artifacts, id).unwrap().unwrap();
    assert_eq!(row.created_at_ms, 123);
    assert_eq!(row.payload_json, format!(r#"{{"sha":"{hash}","size":3}}"#));
    assert!(matches!(
        reader.append(Table::Artifacts, 124, &json!(null)),
        Err(Error::ReadOnly)
    ));

    std::fs::write(dir.path().join("sha256/ba").join(&hash[2..]), b"bad").unwrap();
    assert!(matches!(store.get(&hash), Err(Error::DigestMismatch)));
    assert!(matches!(store.put(b"abc"), Err(Error::DigestMismatch)));
    assert!(matches!(store.get("../escape"), Err(Error::InvalidDigest)));
}

#[test]
fn rejects_order_journals_without_modifying_them() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("orders.sqlite3");
    let db = Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE orders (client_id TEXT PRIMARY KEY, status TEXT)")
        .unwrap();
    drop(db);
    for marker in [0, 0x474C4A52] {
        let db = Connection::open(&path).unwrap();
        db.pragma_update(None, "application_id", marker).unwrap();
        drop(db);
        let before = std::fs::read(&path).unwrap();
        assert!(matches!(
            Registry::open_rw(&path),
            Err(Error::ForeignRegistry(_))
        ));
        assert!(matches!(
            Registry::open_ro(&path),
            Err(Error::ForeignRegistry(_))
        ));
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
}

#[test]
fn rejects_mislabeled_or_modified_registry_schemas() {
    let dir = tempdir().unwrap();
    let mislabeled = dir.path().join("mislabeled.sqlite3");
    let db = Connection::open(&mislabeled).unwrap();
    db.execute_batch(
        "PRAGMA application_id = 0x474C4142;
         PRAGMA user_version = 1;
         CREATE TABLE orders (id INTEGER PRIMARY KEY);",
    )
    .unwrap();
    drop(db);

    let modified = dir.path().join("modified.sqlite3");
    drop(Registry::open_rw(&modified).unwrap());
    let db = Connection::open(&modified).unwrap();
    db.execute_batch("DROP TRIGGER runs_no_update").unwrap();
    drop(db);

    for path in [mislabeled, modified] {
        let before = std::fs::read(&path).unwrap();
        assert!(matches!(
            Registry::open_ro(&path),
            Err(Error::InvalidRegistrySchema)
        ));
        assert!(matches!(
            Registry::open_rw(&path),
            Err(Error::InvalidRegistrySchema)
        ));
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
}

#[test]
fn rejects_lossy_integers_and_uses_jcs_number_format() {
    let dir = tempdir().unwrap();
    let writer = Registry::open_rw(&dir.path().join("lab.sqlite3")).unwrap();
    assert!(matches!(
        writer.append(Table::Runs, 0, &json!({"n": [9_007_199_254_740_993_u64]})),
        Err(Error::UnsafeInteger)
    ));
    let id = writer
        .append(Table::Runs, 1, &json!({"z": 1e-7, "a": "9007199254740993"}))
        .unwrap();
    let record = writer.get(Table::Runs, id).unwrap().unwrap();
    assert_eq!(id, 1);
    assert_eq!(record.payload_json, r#"{"a":"9007199254740993","z":1e-7}"#);
    assert_eq!(
        record.payload_sha256,
        "ee1bf75487167d5931664abb3c9159f187c6fccd82e4fd897ec8b77a52582d42"
    );
}

#[test]
fn concurrent_puts_publish_one_complete_artifact() {
    let dir = tempdir().unwrap();
    let store = ArtifactStore::new(dir.path());
    let bytes = vec![42; 256 * 1024];
    std::thread::scope(|scope| {
        let writers: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| store.put(&bytes).unwrap()))
            .collect();
        let hashes: Vec<_> = writers.into_iter().map(|t| t.join().unwrap()).collect();
        assert!(hashes.iter().all(|hash| hash == &hashes[0]));
        assert_eq!(store.get(&hashes[0]).unwrap(), bytes);
        let shard = dir.path().join("sha256").join(&hashes[0][..2]);
        assert_eq!(std::fs::read_dir(shard).unwrap().count(), 1);
    });
}

#[test]
fn verifies_clean_snapshot_and_rejects_a_modified_event() {
    let dir = tempdir().unwrap();
    let original = dir.path().join("original.sqlite3");
    let writer = Registry::open_rw(&original).unwrap();
    writer
        .append(Table::Runs, 0, &json!({"study": "synthetic"}))
        .unwrap();
    writer
        .append(Table::RunEvents, 1, &json!({"status": "completed"}))
        .unwrap();
    drop(writer);
    Registry::open_ro(&original).unwrap().verify().unwrap();

    let copy = dir.path().join("copy.sqlite3");
    std::fs::copy(&original, &copy).unwrap();
    let raw = Connection::open(&copy).unwrap();
    let trigger: String = raw
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE name = 'run_events_no_update'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    raw.execute_batch(
        "DROP TRIGGER run_events_no_update;
         UPDATE run_events SET payload_json = '{\"status\":\"failed\"}';",
    )
    .unwrap();
    raw.execute_batch(&trigger).unwrap();
    drop(raw);

    let snapshot = Registry::open_ro(&copy).unwrap();
    let before = std::fs::read(&copy).unwrap();
    assert!(matches!(snapshot.verify(), Err(Error::DigestMismatch)));
    assert_eq!(std::fs::read(&copy).unwrap(), before);
    Registry::open_ro(&original).unwrap().verify().unwrap();
}
