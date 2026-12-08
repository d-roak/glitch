use glitch_lab::evidence::dashboard;
use glitch_store::Registry;
use rusqlite::{Connection, params};
use serde_json::json;

use crate::{Result, http::now_ms};

pub(super) fn initialize(db: &Connection) -> Result<()> {
    db.execute_batch(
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
         DELETE FROM backtest_evidence_sync;",
    )?;
    Ok(())
}

/// The jobs DB is the durable outbox. The registry commits first so a crash
/// before the local acknowledgement merely repeats an idempotent append.
pub(crate) fn sync(db: &Connection, registry: &mut Registry) -> Result<()> {
    let namespace: String = db.query_row(
        "SELECT namespace FROM backtest_evidence_source WHERE singleton=1",
        [],
        |row| row.get(0),
    )?;
    let mut statement = db.prepare(
        "SELECT b.id, b.strategy_id, b.strategy_sha256, b.request, b.archive,
                b.state, b.data_sha256, b.error, json_extract(b.result, '$.summary')
         FROM backtests b LEFT JOIN backtest_evidence_sync s ON b.id=s.id
         WHERE s.id IS NULL OR (b.state IN ('done','failed','cancelled') AND b.state != s.state)
         ORDER BY b.id",
    )?;
    let pending = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, Option<String>>(8)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, strategy, version, request, archive, state, data_hash, error, summary) in pending {
        let archive: super::Archive = serde_json::from_str(&archive)?;
        let identity = crate::strategies::sha256(format!("dashboard:{namespace}:{id}").as_bytes());
        let at_ms = now_ms()?;
        let trial_number = dashboard::reserve(
            registry,
            &identity,
            &strategy,
            at_ms,
            &json!({
                "backtest_id": id.to_string(),
                "strategy_sha256": version,
                "request_json": request,
                "instrument": archive.instrument,
                "mock": archive.mock,
            }),
        )?;
        let terminal = matches!(state.as_str(), "done" | "failed" | "cancelled");
        if terminal {
            dashboard::finish(
                registry,
                &identity,
                &strategy,
                at_ms,
                json!({
                    "state": state,
                    "data_sha256": data_hash,
                    "error": error,
                    "summary_json": summary,
                }),
            )?;
        }
        db.execute(
            "INSERT INTO backtest_evidence_sync VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET state=excluded.state, trial_number=excluded.trial_number",
            params![id, state, trial_number],
        )?;
    }
    Ok(())
}
