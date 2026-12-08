use std::sync::{Mutex, MutexGuard};

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::{Period, Result};

const COLUMNS: &str = "id, feed, period, state, buckets_done, buckets_total, error, created_at, started_at, finished_at";

#[derive(Serialize)]
pub(crate) struct Job {
    pub id: i64,
    pub feed: String,
    pub period: String,
    pub state: String,
    pub buckets_done: i64,
    pub buckets_total: i64,
    pub error: Option<String>,
    created_at: i64,
    started_at: Option<i64>,
    finished_at: Option<i64>,
}

fn job(row: &rusqlite::Row<'_>) -> rusqlite::Result<Job> {
    Ok(Job {
        id: row.get(0)?,
        feed: row.get(1)?,
        period: row.get(2)?,
        state: row.get(3)?,
        buckets_done: row.get(4)?,
        buckets_total: row.get(5)?,
        error: row.get(6)?,
        created_at: row.get(7)?,
        started_at: row.get(8)?,
        finished_at: row.get(9)?,
    })
}

pub(crate) struct Queue(Mutex<Connection>);

impl Queue {
    pub fn new(db: Connection) -> Result<Self> {
        db.execute_batch("
            CREATE TABLE IF NOT EXISTS feed_jobs (
                id INTEGER PRIMARY KEY,
                feed TEXT NOT NULL,
                period TEXT NOT NULL,
                state TEXT NOT NULL CHECK(state IN ('queued','running','done','failed','cancelled')),
                buckets_done INTEGER NOT NULL DEFAULT 0 CHECK(buckets_done BETWEEN 0 AND buckets_total),
                buckets_total INTEGER NOT NULL CHECK(buckets_total >= 0),
                error TEXT,
                created_at INTEGER NOT NULL DEFAULT (unixepoch()),
                started_at INTEGER,
                finished_at INTEGER
            ) STRICT;
            CREATE UNIQUE INDEX IF NOT EXISTS active_feed_jobs ON feed_jobs(feed, period)
                WHERE state IN ('queued', 'running');
            UPDATE feed_jobs SET state='failed', error='worker interrupted', finished_at=unixepoch()
                WHERE state='running';
        ")?;
        Ok(Self(Mutex::new(db)))
    }

    fn db(&self) -> Result<MutexGuard<'_, Connection>> {
        self.0
            .lock()
            .map_err(|_| "job database lock poisoned".into())
    }

    pub fn enqueue(&self, feed: &str, period: Period, total: usize) -> Result<i64> {
        let period = period.to_string();
        let db = self.db()?;
        db.execute(
            "INSERT INTO feed_jobs (feed, period, state, buckets_total) VALUES (?1, ?2, 'queued', ?3)
             ON CONFLICT(feed, period) WHERE state IN ('queued','running') DO NOTHING",
            params![feed, period, i64::try_from(total)?],
        )?;
        Ok(db.query_row(
            "SELECT id FROM feed_jobs WHERE feed=?1 AND period=?2 AND state IN ('queued','running')",
            params![feed, period], |row| row.get(0),
        )?)
    }

    pub fn claim(&self) -> Result<Option<Job>> {
        Ok(self
            .db()?
            .query_row(
                &format!(
                    "UPDATE feed_jobs SET state='running', started_at=unixepoch()
             WHERE id=(SELECT id FROM feed_jobs WHERE state='queued' ORDER BY id LIMIT 1)
             RETURNING {COLUMNS}"
                ),
                [],
                job,
            )
            .optional()?)
    }

    pub fn progress(&self, id: i64, done: i64) -> Result<()> {
        transition(self.db()?.execute(
            "UPDATE feed_jobs SET buckets_done=?2 WHERE id=?1 AND state='running'
             AND ?2 BETWEEN buckets_done AND buckets_total",
            params![id, done],
        )?)
    }

    pub fn finish(&self, id: i64, error: Option<&str>) -> Result<()> {
        transition(self.db()?.execute(
            "UPDATE feed_jobs SET state=CASE WHEN ?2 IS NULL THEN 'done' ELSE 'failed' END,
             error=?2, finished_at=unixepoch() WHERE id=?1 AND state='running'
             AND (?2 IS NOT NULL OR buckets_done=buckets_total)",
            params![id, error],
        )?)
    }

    pub fn cancel_unavailable(&self, id: i64) -> Result<()> {
        transition(self.db()?.execute(
            "UPDATE feed_jobs SET state='cancelled', error='feed declaration changed',
             finished_at=unixepoch() WHERE id=?1 AND state='running'",
            [id],
        )?)
    }

    pub fn list(&self) -> Result<Vec<Job>> {
        let db = self.db()?;
        let mut query = db.prepare(&format!("SELECT {COLUMNS} FROM feed_jobs ORDER BY id DESC"))?;
        Ok(query.query_map([], job)?.collect::<rusqlite::Result<_>>()?)
    }
}

fn transition(changed: usize) -> Result<()> {
    if changed == 1 {
        Ok(())
    } else {
        Err("invalid job transition".into())
    }
}

pub(crate) trait Fetcher {
    fn run(&self, job: &Job, progress: &dyn Fn(i64) -> Result<()>) -> Result<()>;
}

pub(crate) struct Noop;

impl Fetcher for Noop {
    fn run(&self, job: &Job, progress: &dyn Fn(i64) -> Result<()>) -> Result<()> {
        progress(job.buckets_total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_recovers_running_jobs_and_preserves_queued_jobs() -> Result<()> {
        let queue = Queue::new(Connection::open_in_memory()?)?;
        let period = Period::parse("2024-02")?;
        let running = queue.enqueue("running", period, 2)?;
        assert_eq!(queue.claim()?.map(|job| job.id), Some(running));
        queue.progress(running, 1)?;
        assert!(queue.finish(running, None).is_err());
        let queued = queue.enqueue("queued", period, 1)?;
        let db = queue.0.into_inner().map_err(|_| "poisoned queue")?;
        let recovered = Queue::new(db)?;
        assert_eq!(recovered.claim()?.map(|job| job.id), Some(queued));
        recovered.cancel_unavailable(queued)?;
        assert!(recovered.claim()?.is_none());
        let jobs = recovered.list()?;
        assert!(jobs.iter().any(|job| job.id == running
            && job.state == "failed"
            && job.buckets_done == 1
            && job.error.as_deref() == Some("worker interrupted")));
        assert!(
            jobs.iter()
                .any(|job| job.id == queued && job.state == "cancelled")
        );
        Ok(())
    }
}
