use glitch_lab::evidence::dashboard;
use glitch_store::Registry;
use rusqlite::{Connection, params};
use serde_json::json;

use crate::{Result, http::now_ms};

pub(super) fn initialize(db: &Connection) -> Result<()> {
    let tx = db.unchecked_transaction()?;
    let mut upgrading_interruption_tracking = false;
    for (column, definition) in [
        ("attempt_nonce", "TEXT"),
        ("claim_nonce", "TEXT"),
        ("evidence_refused", "INTEGER NOT NULL DEFAULT 0"),
        ("evidence_interrupted", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('backtests') WHERE name=?1)",
            [column],
            |row| row.get(0),
        )?;
        if !exists {
            upgrading_interruption_tracking |= column == "evidence_interrupted";
            tx.execute(
                &format!("ALTER TABLE backtests ADD COLUMN {column} {definition}"),
                [],
            )?;
        }
    }
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS backtest_evidence_source (
            singleton INTEGER PRIMARY KEY CHECK(singleton=1),
            namespace TEXT NOT NULL
         ) STRICT;
         INSERT OR IGNORE INTO backtest_evidence_source VALUES (1, lower(hex(randomblob(16))));
         CREATE TABLE IF NOT EXISTS backtest_evidence_sync (
            id INTEGER PRIMARY KEY REFERENCES backtests(id),
            state TEXT NOT NULL,
            trial_number INTEGER NOT NULL
         ) STRICT;
         CREATE TABLE IF NOT EXISTS backtest_evidence_checkpoint (
            singleton INTEGER PRIMARY KEY CHECK(singleton=1),
            registry_identity TEXT NOT NULL,
            ledger_id INTEGER NOT NULL,
            ledger_sha256 TEXT NOT NULL
         ) STRICT;",
    )?;
    if upgrading_interruption_tracking {
        // Earlier supervisors converted running rows in place, before syncing.
        // A claimed cancellation with no terminal acknowledgement is ambiguous.
        tx.execute(
            "UPDATE backtests SET evidence_interrupted=1
             WHERE (state='failed' AND error='worker interrupted')
                OR (state='cancelled' AND claim_nonce IS NOT NULL AND NOT EXISTS (
                    SELECT 1 FROM backtest_evidence_sync
                    WHERE id=backtests.id AND state='cancelled'
                ))",
            [],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Keep acknowledgements for the same append-only history, including after relocation.
/// Reconcile a replacement or restored older registry before starting the API.
pub(crate) fn reconcile(db: &Connection, registry: &mut Registry) -> Result<String> {
    use rusqlite::OptionalExtension;
    let identity = registry.identity(now_ms()?)?;
    let checkpoint = db
        .query_row(
            "SELECT registry_identity, ledger_id, ledger_sha256 FROM backtest_evidence_checkpoint WHERE singleton=1",
            [],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?)),
        )
        .optional()?;
    if let Some((previous, id, digest)) = checkpoint
        && previous == identity
        && registry
            .get(glitch_store::Table::LedgerEntries, id)?
            .is_some_and(|row| row.payload_sha256 == digest)
    {
        return Ok(identity);
    }
    db.execute("DELETE FROM backtest_evidence_sync", [])?;
    Ok(identity)
}

/// The jobs DB is the durable outbox. The registry commits first so a crash
/// before the local acknowledgement merely repeats an idempotent append.
pub(crate) fn sync(
    db: &Connection,
    registry: &mut Registry,
    registry_identity: &str,
    claim: Option<i64>,
) -> Result<()> {
    let mut statement = db.prepare(
        "SELECT b.id, b.strategy_id, b.strategy_sha256, b.request, b.archive,
                b.state, b.data_sha256, b.error, json_extract(b.result, '$.summary'),
                b.attempt_nonce, n.namespace, b.claim_nonce, b.evidence_interrupted
         FROM backtests b CROSS JOIN backtest_evidence_source n
         LEFT JOIN backtest_evidence_sync s ON b.id=s.id
         WHERE b.evidence_refused=0 AND (b.id=?1 OR s.id IS NULL
            OR (b.state IN ('done','failed','cancelled') AND b.state != s.state))
         ORDER BY b.id",
    )?;
    let mut rows = statement.query([claim])?;
    let mut attempts = Vec::new();
    let mut acknowledgements = Vec::new();
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let archive: super::Archive = serde_json::from_str(&row.get::<_, String>(4)?)?;
        let state: String = row.get(5)?;
        let nonce: Option<String> = row.get(9)?;
        let namespace: String = row.get(10)?;
        let key = nonce.map_or_else(
            || format!("dashboard:{namespace}:{id}"),
            |nonce| format!("dashboard:{namespace}:{id}:{nonce}"),
        );
        let terminal = matches!(state.as_str(), "done" | "failed" | "cancelled");
        let interrupted: bool = row.get(12)?;
        let outcome = if terminal && !interrupted {
            Some(json!({
                "state": state,
                "data_sha256": row.get::<_, Option<String>>(6)?,
                "error": row.get::<_, Option<String>>(7)?,
                "summary_json": row.get::<_, Option<String>>(8)?,
            }))
        } else {
            None
        };
        attempts.push(dashboard::Attempt {
            identity: crate::strategies::sha256(key.as_bytes()),
            strategy_id: row.get(1)?,
            provenance: json!({
                "backtest_id": id.to_string(),
                "strategy_sha256": row.get::<_, String>(2)?,
                "request_json": row.get::<_, String>(3)?,
                "instrument": archive.instrument,
                "mock": archive.mock,
            }),
            outcome,
            start: claim == Some(id),
            claim_owner: row.get(11)?,
        });
        acknowledgements.push((id, state));
    }
    drop(rows);
    if attempts.is_empty() {
        return Ok(());
    }
    let (results, checkpoint) = dashboard::import(registry, now_ms()?, attempts)?;
    let tx = db.unchecked_transaction()?;
    for ((id, state), result) in acknowledgements.into_iter().zip(results) {
        let dashboard::ImportResult::Recorded(trial_number) = result else {
            tx.execute(
                "UPDATE backtests SET evidence_refused=1, state='failed',
                    error='replay refused: conflicting research trial' WHERE id=?1",
                [id],
            )?;
            continue;
        };
        tx.execute(
            "INSERT INTO backtest_evidence_sync VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET state=excluded.state, trial_number=excluded.trial_number",
            params![id, state, trial_number],
        )?;
    }
    tx.execute(
        "INSERT INTO backtest_evidence_checkpoint VALUES (1, ?1, ?2, ?3)
         ON CONFLICT(singleton) DO UPDATE SET registry_identity=excluded.registry_identity,
            ledger_id=excluded.ledger_id, ledger_sha256=excluded.ledger_sha256",
        params![registry_identity, checkpoint.id, checkpoint.payload_sha256],
    )?;
    tx.commit()?;
    Ok(())
}
