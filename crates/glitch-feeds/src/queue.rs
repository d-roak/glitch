use std::sync::{Mutex, MutexGuard};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{Period, Result, freshness::FetchedWindow};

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
            CREATE TABLE IF NOT EXISTS fetched_windows (
                id INTEGER PRIMARY KEY,
                job_id INTEGER NOT NULL REFERENCES feed_jobs(id),
                start_minute INTEGER NOT NULL CHECK(start_minute >= 0),
                end_minute INTEGER NOT NULL CHECK(end_minute > start_minute),
                retrieved_at_ms INTEGER NOT NULL CHECK(retrieved_at_ms >= 0),
                source_rtt_ms INTEGER NOT NULL CHECK(source_rtt_ms >= 0)
            ) STRICT;
            CREATE INDEX IF NOT EXISTS fetched_windows_job ON fetched_windows(job_id);
            UPDATE feed_jobs SET state='failed', error='worker interrupted', finished_at=unixepoch()
                WHERE state='running';
        ")?;
        // A NULL close preserves the original dense-window semantics.
        let has_close: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('fetched_windows')
             WHERE name='last_candle_end_ms')",
            [],
            |row| row.get(0),
        )?;
        if !has_close {
            db.execute(
                "ALTER TABLE fetched_windows ADD COLUMN last_candle_end_ms INTEGER",
                [],
            )?;
        }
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
             WHERE id=(SELECT q.id FROM feed_jobs q WHERE q.state='queued'
                AND NOT EXISTS (SELECT 1 FROM feed_jobs r WHERE r.feed=q.feed AND r.state='running')
                ORDER BY q.id LIMIT 1)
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

    pub fn record_window(&self, job: &Job, interval: i64, window: FetchedWindow) -> Result<()> {
        let (start, end) = Period::parse(&job.period)?.bounds();
        if interval <= 0
            || window.start < start
            || window.end > end
            || window.start >= window.end
            || window.start % interval != 0
            || window.end % interval != 0
            || window.retrieved_at_ms < 0
            || window.source_rtt_ms < 0
            || window.last_candle_end_ms.is_some_and(|close| {
                close != 0
                    && (close <= window.start * crate::freshness::MINUTE_MS
                        || close > window.end * crate::freshness::MINUTE_MS
                        || close % (interval * crate::freshness::MINUTE_MS) != 0)
            })
        {
            return Err("invalid fetched window".into());
        }
        let db = self.db()?;
        // Reusing a validated page can restore evidence after a crash between
        // the file commit and the SQLite write. Keep one row per observation.
        db.execute(
            "INSERT INTO fetched_windows (job_id, start_minute, end_minute, retrieved_at_ms,
                                           source_rtt_ms, last_candle_end_ms)
             SELECT j.id, ?2, ?3, ?4, ?5, ?6 FROM feed_jobs j WHERE j.id=?1 AND j.state='running'
             AND NOT EXISTS (
                 SELECT 1 FROM fetched_windows w JOIN feed_jobs previous ON previous.id=w.job_id
                 WHERE previous.feed=j.feed AND w.start_minute=?2 AND w.end_minute=?3
                   AND w.retrieved_at_ms=?4 AND w.source_rtt_ms=?5 AND w.last_candle_end_ms IS ?6
             )",
            params![
                job.id,
                window.start,
                window.end,
                window.retrieved_at_ms,
                window.source_rtt_ms,
                window.last_candle_end_ms
            ],
        )
        .and_then(|changed| {
            if changed == 0 {
                db.query_row(
                    "SELECT id FROM feed_jobs WHERE id=?1 AND state='running'",
                    [job.id],
                    |_| Ok(()),
                )
            } else {
                Ok(())
            }
        })?;
        Ok(())
    }

    pub fn windows(&self, feed: &str) -> Result<Vec<FetchedWindow>> {
        let db = self.db()?;
        let mut query = db.prepare(
            "SELECT w.start_minute, w.end_minute, w.retrieved_at_ms, w.source_rtt_ms, w.last_candle_end_ms
             FROM fetched_windows w JOIN feed_jobs j ON j.id=w.job_id
             WHERE j.feed=?1 ORDER BY w.id",
        )?;
        Ok(query
            .query_map([feed], |row| {
                Ok(FetchedWindow {
                    start: row.get(0)?,
                    end: row.get(1)?,
                    retrieved_at_ms: row.get(2)?,
                    source_rtt_ms: row.get(3)?,
                    last_candle_end_ms: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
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

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LiveCapability {
    None,
    Poll,
    Stream,
}

#[derive(Serialize)]
pub(crate) struct Capabilities {
    pub live: LiveCapability,
    pub poll_offset_ms: Option<u64>,
    pub history_start: Option<String>,
    pub page_size: Option<u64>,
    pub request_budget: Option<u64>,
    pub empty_windows: bool,
}

pub(crate) struct Work<'a> {
    pub job: &'a Job,
    pub progress: &'a dyn Fn(i64) -> Result<()>,
    pub record_window: &'a dyn Fn(FetchedWindow) -> Result<()>,
}

pub(crate) trait Fetcher {
    fn run(&mut self, work: Work<'_>) -> Result<()>;
}

pub(crate) struct Noop;

impl Noop {
    pub fn capabilities() -> Capabilities {
        Capabilities {
            live: LiveCapability::None,
            poll_offset_ms: None,
            history_start: None,
            page_size: None,
            request_budget: None,
            empty_windows: false,
        }
    }
}

impl Fetcher for Noop {
    fn run(&mut self, work: Work<'_>) -> Result<()> {
        // A no-op cannot truthfully supply any successful fetch observations.
        let Work {
            job,
            progress,
            record_window: _record_window,
        } = work;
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
