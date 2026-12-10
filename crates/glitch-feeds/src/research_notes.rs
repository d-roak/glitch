use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    Result,
    http::{Response, error},
    queue::Queue,
};

pub fn initialize(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS hypothesis_drafts (
            id INTEGER PRIMARY KEY,
            revision INTEGER NOT NULL DEFAULT 1,
            hypothesis TEXT NOT NULL,
            rationale TEXT NOT NULL,
            failure_mode TEXT NOT NULL
        ) STRICT;
        CREATE TABLE IF NOT EXISTS backtest_notes (
            id INTEGER PRIMARY KEY,
            backtest_id INTEGER NOT NULL REFERENCES backtests(id),
            attempt_nonce TEXT,
            body TEXT NOT NULL,
            created_at INTEGER NOT NULL DEFAULT (unixepoch())
        ) STRICT;
        CREATE INDEX IF NOT EXISTS backtest_notes_run ON backtest_notes(backtest_id, id);",
    )?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hypothesis {
    revision: Option<i64>,
    hypothesis: String,
    rationale: String,
    failure_mode: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    body: String,
}

fn valid_text(value: &str, max_bytes: usize) -> bool {
    !value.trim().is_empty()
        && value.len() <= max_bytes
        && !value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}

pub fn ideas(queue: &Queue, method: &str, id: Option<i64>, body: &[u8]) -> Result<Response> {
    let db = queue.db()?;
    if method == "GET" && id.is_none() {
        let mut stmt = db.prepare(
            "SELECT CAST(id AS TEXT), revision, hypothesis, rationale, failure_mode
             FROM hypothesis_drafts ORDER BY id DESC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "revision": row.get::<_, i64>(1)?,
                    "hypothesis": row.get::<_, String>(2)?,
                    "rationale": row.get::<_, String>(3)?,
                    "failure_mode": row.get::<_, String>(4)?,
                }))
            })?
            .collect::<rusqlite::Result<Vec<Value>>>()?;
        return Ok((200, json!({"ideas": rows})));
    }
    if !matches!((method, id), ("POST", None) | ("PUT", Some(_))) {
        return Ok(error(405, "method not allowed"));
    }
    let Ok(input) = serde_json::from_slice::<Hypothesis>(body) else {
        return Ok(error(400, "invalid hypothesis fields"));
    };
    if ![&input.hypothesis, &input.rationale, &input.failure_mode]
        .into_iter()
        .all(|text| valid_text(text, 2048))
    {
        return Ok(error(400, "each field needs 1 to 2048 bytes of text"));
    }
    let fields = [
        input.hypothesis.trim(),
        input.rationale.trim(),
        input.failure_mode.trim(),
    ];
    match (id, input.revision) {
        (None, None) => {
            db.execute(
                "INSERT INTO hypothesis_drafts(hypothesis, rationale, failure_mode)
                 VALUES (?1, ?2, ?3)",
                fields,
            )?;
            Ok((201, json!({"id": db.last_insert_rowid().to_string()})))
        }
        (Some(id), Some(revision)) if revision > 0 => {
            let changed = db.execute(
                "UPDATE hypothesis_drafts SET hypothesis=?1, rationale=?2, failure_mode=?3,
                    revision=revision+1 WHERE id=?4 AND revision=?5",
                params![fields[0], fields[1], fields[2], id, revision],
            )?;
            if changed == 0 {
                return Ok(error(
                    409,
                    "draft changed or disappeared; reload before editing",
                ));
            }
            Ok((200, json!({"id": id.to_string()})))
        }
        _ => Ok(error(
            400,
            "provide the current revision only when updating a draft",
        )),
    }
}

pub fn notes(queue: &Queue, method: &str, id: i64, body: &[u8]) -> Result<Response> {
    let db = queue.db()?;
    match method {
        "GET" if body.is_empty() => {
            let exists: bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM backtests WHERE id=?1)",
                [id],
                |row| row.get(0),
            )?;
            if !exists {
                return Ok(error(404, "unknown backtest"));
            }
            let mut stmt = db.prepare(
                "SELECT CAST(n.id AS TEXT), n.body, n.created_at
                 FROM backtest_notes n JOIN backtests b
                   ON b.id=n.backtest_id AND b.attempt_nonce IS n.attempt_nonce
                 WHERE b.id=?1 ORDER BY n.id DESC",
            )?;
            let rows = stmt
                .query_map([id], |row| {
                    Ok(json!({
                        "id": row.get::<_, String>(0)?,
                        "body": row.get::<_, String>(1)?,
                        "created_at": row.get::<_, i64>(2)?,
                    }))
                })?
                .collect::<rusqlite::Result<Vec<Value>>>()?;
            Ok((200, json!({"notes": rows})))
        }
        "GET" => Ok(error(400, "unexpected body")),
        "POST" => {
            let Ok(note) = serde_json::from_slice::<Note>(body) else {
                return Ok(error(400, "invalid note fields"));
            };
            if !valid_text(&note.body, 2048) {
                return Ok(error(400, "note needs 1 to 2048 bytes of text"));
            }
            let changed = db.execute(
                "INSERT INTO backtest_notes(backtest_id, attempt_nonce, body)
                 SELECT id, attempt_nonce, ?2 FROM backtests WHERE id=?1",
                params![id, note.body.trim()],
            )?;
            if changed == 0 {
                return Ok(error(404, "unknown backtest"));
            }
            Ok((201, json!({"id": db.last_insert_rowid().to_string()})))
        }
        _ => Ok(error(405, "method not allowed")),
    }
}
