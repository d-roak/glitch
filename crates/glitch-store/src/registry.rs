use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::Path;

use rusqlite::backup::{Backup, StepResult};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde_json::Value;
use tempfile::NamedTempFile;

use crate::{Error, sha256};

const APPLICATION_ID: i32 = 0x474C4142; // GLAB
const SCHEMA_VERSION: i32 = 1;

#[derive(Debug, Clone, Copy)]
pub enum Table {
    Runs,
    RunEvents,
    Datasets,
    Artifacts,
    LedgerEntries,
    Inspections,
}

impl Table {
    const ALL: [Self; 6] = [
        Self::Runs,
        Self::RunEvents,
        Self::Datasets,
        Self::Artifacts,
        Self::LedgerEntries,
        Self::Inspections,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Runs => "runs",
            Self::RunEvents => "run_events",
            Self::Datasets => "datasets",
            Self::Artifacts => "artifacts",
            Self::LedgerEntries => "ledger_entries",
            Self::Inspections => "inspections",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Record {
    pub id: i64,
    pub created_at_ms: i64,
    pub payload_json: String,
    pub payload_sha256: String,
}

pub struct TrialAppend {
    pub ledger: Value,
    pub run: Option<Value>,
}

pub struct Registry {
    db: Connection,
    writable: bool,
}

impl Registry {
    /// Open the lab runner's write connection and initialize an empty database.
    pub fn open_rw(path: &Path) -> Result<Self, Error> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE;
        let mut db = Connection::open_with_flags(path, flags)?;
        version(&db, true)?;
        db.pragma_update(None, "synchronous", "FULL")?;
        let journal_mode: String =
            db.query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))?;
        if !journal_mode.eq_ignore_ascii_case("delete") {
            return Err(rusqlite::Error::InvalidQuery.into());
        }

        let migration = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if version(&migration, true)? == 0 {
            create_v1(&migration)?;
        }
        migration.commit()?;
        Ok(Self { db, writable: true })
    }

    /// Run a study session under a nonblocking advisory lock on a sidecar
    /// file. SQLite's transaction locks still protect individual operations.
    /// The lock must not sit on the database inode: on macOS `flock` and
    /// SQLite's `fcntl` locks share one lock table, so SQLite would report
    /// "database is locked" to the lock holder's own writes.
    pub fn with_writer_lock<T, E: From<Error>>(
        &self,
        action: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        if !self.writable {
            return Err(Error::ReadOnly.into());
        }
        let path = Path::new(self.db.path().ok_or(Error::InvalidPath)?);
        let mut lock_path = path.as_os_str().to_os_string();
        lock_path.push(".writer-lock");
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(Error::from)?;
        file.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => Error::WriterLocked(path.into()),
            TryLockError::Error(error) => error.into(),
        })?;
        let result = action();
        // Another thread may have forked while the session was active. Release
        // the lock even if that child's copy of the descriptor has yet to close.
        file.unlock().map_err(Error::from)?;
        result
    }

    /// Publish a verified, point-in-time SQLite backup to a new file.
    /// The source uses SQLite locking even when it happens to be settled.
    pub fn export_snapshot(source: &Path, destination: &Path) -> Result<(), Error> {
        let source = fs::canonicalize(source)?;
        let name = destination.file_name().ok_or(Error::InvalidPath)?;
        let parent = destination.parent().ok_or(Error::InvalidPath)?;
        let parent = fs::canonicalize(if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        })?;
        if source.parent() == Some(parent.as_path()) {
            return Err(Error::SnapshotDirectory);
        }
        let destination = parent.join(name);
        let source = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        version(&source, false)?;

        let staged = NamedTempFile::new_in(&parent)?;
        let mut copy =
            Connection::open_with_flags(staged.path(), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        // One step holds a single SQLite read snapshot and avoids an unbounded
        // retry loop if the writer is busy.
        if Backup::new(&source, &mut copy)?.step(-1)? != StepResult::Done {
            return Err(Error::SnapshotBusy);
        }
        let journal_mode: String =
            copy.query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))?;
        if !journal_mode.eq_ignore_ascii_case("delete") {
            return Err(Error::UnsettledSnapshot);
        }
        drop(copy);
        Self::open_ro(staged.path())?.verify()?;
        staged.as_file().sync_all()?;
        staged
            .persist_noclobber(destination)
            .map_err(|error| error.error)?;
        File::open(parent)?.sync_all()?;
        Ok(())
    }

    /// Open a settled snapshot. The caller must keep the file unchanged for
    /// the reader's lifetime because SQLite disables locking in immutable mode.
    pub fn open_ro(path: &Path) -> Result<Self, Error> {
        let path = fs::canonicalize(path)?;
        for suffix in ["-journal", "-wal", "-shm"] {
            let mut sidecar = path.as_os_str().to_os_string();
            sidecar.push(suffix);
            if Path::new(&sidecar).try_exists()? {
                return Err(Error::UnsettledSnapshot);
            }
        }
        let uri = immutable_uri(&path)?;
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI;
        let db = Connection::open_with_flags(uri.as_str(), flags)?;
        db.pragma_update(None, "query_only", true)?;
        version(&db, false)?;
        Ok(Self {
            db,
            writable: false,
        })
    }

    /// Append a new record using RFC 8785 JSON. Exact decimals and integers
    /// outside the interoperable range belong in JSON strings.
    pub fn append(&self, table: Table, created_at_ms: i64, payload: &Value) -> Result<i64, Error> {
        if !self.writable {
            return Err(Error::ReadOnly);
        }
        append(&self.db, table, created_at_ms, payload)
    }

    /// Append only if the table still ends at the supplied checkpoint.
    pub fn append_after(
        &self,
        table: Table,
        expected_tail: Option<i64>,
        created_at_ms: i64,
        payload: &Value,
    ) -> Result<i64, Error> {
        if !self.writable {
            return Err(Error::ReadOnly);
        }
        let transaction =
            rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let sql = format!("SELECT max(id) FROM {}", table.name());
        let tail = transaction.query_row(&sql, [], |row| row.get::<_, Option<i64>>(0))?;
        if tail != expected_tail {
            return Err(Error::ChangedTail);
        }
        let id = append(&transaction, table, created_at_ms, payload)?;
        transaction.commit()?;
        Ok(id)
    }

    /// Return the first record for an application-defined identity, or insert it.
    /// The immediate transaction serializes identity checks across writers.
    pub fn get_or_append(
        &mut self,
        table: Table,
        created_at_ms: i64,
        identity: &str,
        payload: &Value,
    ) -> Result<Record, Error> {
        if !self.writable {
            return Err(Error::ReadOnly);
        }
        let transaction = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let sql = format!(
            "SELECT id FROM {} WHERE json_extract(payload_json, '$.identity') = ?1 ORDER BY id LIMIT 1",
            table.name()
        );
        let id = transaction
            .query_row(&sql, [identity], |row| row.get(0))
            .optional()?;
        let id = match id {
            Some(id) => id,
            None => {
                let mut payload = payload.clone();
                let fields = payload.as_object_mut().ok_or(Error::InvalidIdentity)?;
                fields.insert("identity".into(), Value::String(identity.into()));
                append(&transaction, table, created_at_ms, &payload)?
            }
        };
        let record = get(&transaction, table, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        transaction.commit()?;
        Ok(record)
    }

    /// Inspect and append under one SQLite write lock. Returning an error from
    /// the callback rolls back the operation. Record domain rejections as
    /// payloads if they must survive the transaction.
    pub fn append_checked(
        &mut self,
        table: Table,
        created_at_ms: i64,
        prepare: impl FnOnce(Vec<Record>) -> Result<Value, Error>,
    ) -> Result<Value, Error> {
        if !self.writable {
            return Err(Error::ReadOnly);
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let payload = prepare(records(&tx, table)?)?;
        append(&tx, table, created_at_ms, &payload)?;
        tx.commit()?;
        Ok(payload)
    }

    /// Persist a registry identifier without altering any existing evidence rows.
    pub fn identity(&mut self, at_ms: i64) -> Result<String, Error> {
        let nonce: String = self
            .db
            .query_row("SELECT lower(hex(randomblob(16)))", [], |row| row.get(0))?;
        let record = self.get_or_append(
            Table::Artifacts,
            at_ms,
            "glitch.registry.identity.v1",
            &serde_json::json!({"kind": "registry_identity", "nonce": nonce}),
        )?;
        let payload: Value = serde_json::from_str(&record.payload_json)?;
        payload
            .get("nonce")
            .and_then(Value::as_str)
            .filter(|nonce| nonce.len() == 32)
            .map(str::to_owned)
            .ok_or(Error::InvalidIdentity)
    }

    /// Prepare a batch against one write-locked snapshot and return its ledger checkpoint.
    pub fn append_trial_runs<T>(
        &mut self,
        created_at_ms: i64,
        prepare: impl FnOnce(Vec<Record>, Vec<Record>) -> Result<(T, Vec<TrialAppend>), Error>,
    ) -> Result<(T, Record), Error> {
        if !self.writable {
            return Err(Error::ReadOnly);
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let ledger = records(&tx, Table::LedgerEntries)?;
        let previous = ledger.last().map(|row| row.id);
        let (result, additions) = prepare(ledger, records(&tx, Table::Runs)?)?;
        let mut tail = previous;
        for TrialAppend { ledger, run } in additions {
            tail = Some(append(&tx, Table::LedgerEntries, created_at_ms, &ledger)?);
            if let Some(run) = run {
                append(&tx, Table::Runs, created_at_ms, &run)?;
            }
        }
        let checkpoint = get(
            &tx,
            Table::LedgerEntries,
            tail.ok_or(Error::InvalidIdentity)?,
        )?
        .ok_or(Error::InvalidIdentity)?;
        tx.commit()?;
        Ok((result, checkpoint))
    }

    pub fn records(&self, table: Table) -> Result<Vec<Record>, Error> {
        records(&self.db, table)
    }

    pub fn get(&self, table: Table, id: i64) -> Result<Option<Record>, Error> {
        get(&self.db, table, id)
    }

    /// Check every stored payload digest in a single read transaction.
    pub fn verify(&self) -> Result<(), Error> {
        let snapshot =
            rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Deferred)?;
        for table in Table::ALL {
            let mut statement = ordered_records(&snapshot, table)?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                read_record(row)?;
            }
        }
        snapshot.commit()?;
        Ok(())
    }
}

fn append(
    db: &Connection,
    table: Table,
    created_at_ms: i64,
    payload: &Value,
) -> Result<i64, Error> {
    validate_numbers(payload)?;
    let payload = serde_json_canonicalizer::to_string(payload)?;
    let digest = sha256(payload.as_bytes());
    let sql = format!(
        "INSERT INTO {} (created_at_ms, payload_json, payload_sha256)
             VALUES (?1, ?2, ?3)",
        table.name()
    );
    let id = db
        .prepare(&sql)?
        .insert(params![created_at_ms, payload, digest])?;
    Ok(id)
}

fn get(db: &Connection, table: Table, id: i64) -> Result<Option<Record>, Error> {
    let sql = format!(
        "SELECT id, created_at_ms, payload_json, payload_sha256 FROM {} WHERE id = ?1",
        table.name()
    );
    let mut statement = db.prepare(&sql)?;
    statement.query([id])?.next()?.map(read_record).transpose()
}

fn records(db: &Connection, table: Table) -> Result<Vec<Record>, Error> {
    let mut statement = ordered_records(db, table)?;
    statement.query_and_then([], read_record)?.collect()
}

fn ordered_records(db: &Connection, table: Table) -> Result<rusqlite::Statement<'_>, Error> {
    let sql = format!(
        "SELECT id, created_at_ms, payload_json, payload_sha256 FROM {} ORDER BY id",
        table.name()
    );
    Ok(db.prepare(&sql)?)
}

fn read_record(row: &rusqlite::Row<'_>) -> Result<Record, Error> {
    let record = Record {
        id: row.get(0)?,
        created_at_ms: row.get(1)?,
        payload_json: row.get(2)?,
        payload_sha256: row.get(3)?,
    };
    if sha256(record.payload_json.as_bytes()) != record.payload_sha256 {
        return Err(Error::DigestMismatch);
    }
    Ok(record)
}

fn version(db: &Connection, allow_initialization: bool) -> Result<i32, Error> {
    let application_id: i32 = db.pragma_query_value(None, "application_id", |row| row.get(0))?;
    let version: i32 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if application_id == APPLICATION_ID {
        return match version {
            SCHEMA_VERSION => {
                validate_schema(db)?;
                Ok(version)
            }
            _ => Err(Error::UnsupportedVersion(version)),
        };
    }
    if allow_initialization && application_id == 0 && version == 0 {
        let occupied: bool =
            db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema)", [], |row| {
                row.get(0)
            })?;
        if !occupied {
            return Ok(0);
        }
    }
    Err(Error::ForeignRegistry(application_id))
}

fn table_schema(table: Table) -> [String; 4] {
    let table = table.name();
    [
        format!(
            "CREATE TABLE {table} (
                id INTEGER PRIMARY KEY CHECK (id > 0),
                created_at_ms INTEGER NOT NULL,
                payload_json TEXT NOT NULL CHECK (json_valid(payload_json)),
                payload_sha256 TEXT NOT NULL CHECK (
                    length(payload_sha256) = 64 AND payload_sha256 NOT GLOB '*[^0-9a-f]*'
                )
             ) STRICT"
        ),
        format!(
            "CREATE TRIGGER {table}_no_update BEFORE UPDATE ON {table}
                BEGIN SELECT RAISE(ABORT, 'append-only registry'); END"
        ),
        format!(
            "CREATE TRIGGER {table}_no_delete BEFORE DELETE ON {table}
                BEGIN SELECT RAISE(ABORT, 'append-only registry'); END"
        ),
        format!(
            "CREATE TRIGGER {table}_no_replace BEFORE INSERT ON {table}
                WHEN EXISTS (SELECT 1 FROM {table} WHERE id = NEW.id)
                BEGIN SELECT RAISE(ABORT, 'append-only registry'); END"
        ),
    ]
}

fn validate_schema(db: &Connection) -> Result<(), Error> {
    // Keep the v1 DDL byte-for-byte compatible with SQLite's stored definitions
    // for existing registries, including their append-only triggers.
    let mut expected: Vec<_> = Table::ALL.into_iter().flat_map(table_schema).collect();
    expected.sort_unstable();
    let mut query = db.prepare("SELECT coalesce(sql, '') FROM main.sqlite_schema ORDER BY sql")?;
    let actual = query
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    if actual != expected {
        return Err(Error::InvalidRegistrySchema);
    }
    Ok(())
}

fn create_v1(db: &Connection) -> Result<(), Error> {
    for statement in Table::ALL.into_iter().flat_map(table_schema) {
        db.execute(&statement, [])?;
    }
    db.pragma_update(None, "application_id", APPLICATION_ID)?;
    db.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(())
}

fn validate_numbers(value: &Value) -> Result<(), Error> {
    const MAX_SAFE: u64 = (1 << 53) - 1;
    match value {
        Value::Number(number)
            if number.as_u64().is_some_and(|n| n > MAX_SAFE)
                || number.as_i64().is_some_and(|n| n.unsigned_abs() > MAX_SAFE) =>
        {
            Err(Error::UnsafeInteger)
        }
        Value::Array(values) => values.iter().try_for_each(validate_numbers),
        Value::Object(object) => object.values().try_for_each(validate_numbers),
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn immutable_uri(path: &Path) -> Result<String, Error> {
    use std::os::unix::ffi::OsStrExt;

    use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_encode};

    if !path.is_absolute() {
        return Err(Error::InvalidPath);
    }
    const PATH_ESCAPE: &AsciiSet = &NON_ALPHANUMERIC.remove(b'/');
    let encoded = percent_encode(path.as_os_str().as_bytes(), PATH_ESCAPE);
    Ok(format!("file:{encoded}?immutable=1"))
}

#[cfg(not(unix))]
fn immutable_uri(_path: &Path) -> Result<String, Error> {
    Err(Error::InvalidPath)
}
