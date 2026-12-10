use std::sync::{Mutex, MutexGuard};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{Period, Result, freshness::FetchedWindow};

const JOB_FIELDS: &str = "id, feed, period, state, buckets_done, buckets_total, error, created_at, started_at, finished_at, quarantined";

#[derive(Serialize)]
pub(crate) struct Job {
    pub id: i64,
    pub feed: String,
    pub period: String,
    pub state: String,
    pub buckets_done: i64,
    pub buckets_total: i64,
    pub error: Option<String>,
    #[serde(skip)]
    pub quarantined: bool,
    pub cancel_requested: bool,
    created_at: i64,
    started_at: Option<i64>,
    finished_at: Option<i64>,
    pub scheduled_bucket_end_ms: Option<i64>,
    pub scheduled_due_ms: Option<i64>,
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
        quarantined: row.get(10)?,
        scheduled_bucket_end_ms: row.get(11)?,
        scheduled_due_ms: row.get(12)?,
        cancel_requested: row.get(13)?,
    })
}

pub(crate) enum Cancel {
    Cancelled,
    Requested,
    Terminal,
    Missing,
}

pub(crate) struct Queue(
    Mutex<Connection>,
    Option<(String, Mutex<glitch_store::Registry>)>,
);

pub(crate) struct DatasetCatalogEntry {
    pub label: Option<String>,
    pub hidden: bool,
}

impl Queue {
    #[cfg(test)]
    pub fn new(db: Connection) -> Result<Self> {
        Self::open(db, None)
    }

    pub fn open(mut db: Connection, evidence: Option<glitch_store::Registry>) -> Result<Self> {
        db.execute_batch("
            CREATE TABLE IF NOT EXISTS user_feeds (
                id TEXT PRIMARY KEY NOT NULL,
                connector TEXT NOT NULL CHECK(connector='coinbase_candles'),
                instrument TEXT NOT NULL CHECK(instrument IN ('BTC-USD', 'ETH-USD')),
                interval_minutes INTEGER NOT NULL CHECK(interval_minutes IN (1, 60)),
                start TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0, 1)),
                deleted INTEGER NOT NULL DEFAULT 0 CHECK(deleted IN (0, 1))
            ) STRICT;
            CREATE TABLE IF NOT EXISTS dataset_catalog (
                id TEXT PRIMARY KEY NOT NULL,
                label TEXT,
                hidden INTEGER NOT NULL CHECK(hidden IN (0, 1))
            ) STRICT;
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
            CREATE TABLE IF NOT EXISTS paused_feed_schedules (
                feed TEXT PRIMARY KEY NOT NULL
            ) STRICT;
            CREATE TABLE IF NOT EXISTS scheduled_feed_jobs (
                job_id INTEGER PRIMARY KEY REFERENCES feed_jobs(id),
                feed TEXT NOT NULL,
                bucket_end_ms INTEGER NOT NULL CHECK(bucket_end_ms > 0),
                due_ms INTEGER NOT NULL CHECK(due_ms >= bucket_end_ms),
                UNIQUE(feed, bucket_end_ms)
            ) STRICT;
            CREATE TABLE IF NOT EXISTS fetched_windows (
                id INTEGER PRIMARY KEY,
                job_id INTEGER NOT NULL REFERENCES feed_jobs(id),
                start_minute INTEGER NOT NULL CHECK(start_minute >= 0),
                end_minute INTEGER NOT NULL CHECK(end_minute > start_minute),
                retrieved_at_ms INTEGER NOT NULL CHECK(retrieved_at_ms >= 0),
                source_rtt_ms INTEGER NOT NULL CHECK(source_rtt_ms >= 0)
            ) STRICT;
            CREATE INDEX IF NOT EXISTS fetched_windows_job ON fetched_windows(job_id);
            CREATE TABLE IF NOT EXISTS feed_job_cancellations (
                job_id INTEGER PRIMARY KEY REFERENCES feed_jobs(id)
            ) STRICT;
            UPDATE feed_jobs SET state='cancelled', finished_at=unixepoch()
                WHERE state='running' AND id IN (SELECT job_id FROM feed_job_cancellations);
            UPDATE feed_jobs SET state='failed', error='worker interrupted', finished_at=unixepoch()
                WHERE state='running';
        ")?;
        crate::user_feeds::migrate(&mut db)?;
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
        let has_quarantine: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('feed_jobs')
             WHERE name='quarantined')",
            [],
            |row| row.get(0),
        )?;
        if !has_quarantine {
            db.execute(
                "ALTER TABLE feed_jobs ADD COLUMN quarantined INTEGER NOT NULL DEFAULT 0
                 CHECK(quarantined IN (0, 1))",
                [],
            )?;
        }
        crate::strategies::initialize(&mut db)?;
        crate::backtests::initialize(&db)?;
        crate::research_notes::initialize(&db)?;
        let evidence = if let Some(mut registry) = evidence {
            let identity = crate::backtests::evidence::reconcile(&db, &mut registry)?;
            Some((identity, Mutex::new(registry)))
        } else {
            None
        };
        let queue = Self(Mutex::new(db), evidence);
        queue.sync_evidence(&*queue.db()?)?;
        Ok(queue)
    }

    pub(crate) fn sync_evidence(&self, db: &Connection) -> Result<()> {
        self.sync_backtest(db, None)
    }

    pub(crate) fn sync_backtest(&self, db: &Connection, claim: Option<i64>) -> Result<()> {
        if let Some((identity, evidence)) = &self.1 {
            let mut registry = evidence
                .lock()
                .map_err(|_| "evidence database lock poisoned")?;
            crate::backtests::evidence::sync(db, &mut registry, identity, claim)?;
        }
        Ok(())
    }

    pub(crate) fn evidence(&self) -> Result<MutexGuard<'_, glitch_store::Registry>> {
        self.1
            .as_ref()
            .ok_or("evidence database unavailable")?
            .1
            .lock()
            .map_err(|_| "evidence database lock poisoned".into())
    }

    pub(crate) fn db(&self) -> Result<MutexGuard<'_, Connection>> {
        self.0
            .lock()
            .map_err(|_| "job database lock poisoned".into())
    }

    pub fn dataset_catalog(
        &self,
    ) -> Result<std::collections::BTreeMap<String, DatasetCatalogEntry>> {
        let db = self.db()?;
        let mut query = db.prepare("SELECT id, label, hidden FROM dataset_catalog")?;
        Ok(query
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    DatasetCatalogEntry {
                        label: row.get(1)?,
                        hidden: row.get(2)?,
                    },
                ))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn label_dataset(&self, id: &str, label: &str) -> Result<bool> {
        Ok(self.db()?.execute(
            "INSERT INTO dataset_catalog (id, label, hidden) VALUES (?1, ?2, 0)
             ON CONFLICT(id) DO UPDATE SET label=excluded.label WHERE hidden=0",
            params![id, label],
        )? != 0)
    }

    pub fn hide_dataset(&self, id: &str) -> Result<()> {
        self.db()?.execute(
            "INSERT INTO dataset_catalog (id, hidden) VALUES (?1, 1)
             ON CONFLICT(id) DO UPDATE SET hidden=1",
            [id],
        )?;
        Ok(())
    }

    #[cfg(test)]
    pub fn enqueue(&self, feed: &str, period: Period, total: usize) -> Result<i64> {
        self.enqueue_enabled(feed, period, total)?
            .ok_or_else(|| "feed is disabled or removed".into())
    }

    pub fn enqueue_enabled(&self, feed: &str, period: Period, total: usize) -> Result<Option<i64>> {
        let period = period.to_string();
        let db = self.db()?;
        if feed.starts_with(crate::user_feeds::PREFIX)
            && !db.query_row(
                "SELECT EXISTS(SELECT 1 FROM user_feeds WHERE id=?1 AND enabled=1 AND deleted=0)",
                [feed],
                |row| row.get::<_, bool>(0),
            )?
        {
            return Ok(None);
        }
        db.execute(
            "INSERT INTO feed_jobs (feed, period, state, buckets_total) VALUES (?1, ?2, 'queued', ?3)
             ON CONFLICT(feed, period) WHERE state IN ('queued','running') DO NOTHING",
            params![feed, period, i64::try_from(total)?],
        )?;
        Ok(db
            .query_row(
                "SELECT j.id FROM feed_jobs j
             WHERE j.feed=?1 AND j.period=?2 AND j.state IN ('queued','running')
                 AND NOT EXISTS (SELECT 1 FROM scheduled_feed_jobs s WHERE s.job_id=j.id)",
                params![feed, period],
                |row| row.get(0),
            )
            .optional()?)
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
             RETURNING {JOB_FIELDS}, NULL, NULL, 0"
                ),
                [],
                job,
            )
            .optional()?)
    }

    pub fn following(&self, feed: &str) -> Result<bool> {
        Ok(self.db()?.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM paused_feed_schedules WHERE feed=?1)",
            [feed],
            |row| row.get(0),
        )?)
    }

    pub fn set_following(&self, feed: &str, following: bool) -> Result<()> {
        self.db()?.execute(
            if following {
                "DELETE FROM paused_feed_schedules WHERE feed=?1"
            } else {
                "INSERT INTO paused_feed_schedules (feed) VALUES (?1) ON CONFLICT DO NOTHING"
            },
            [feed],
        )?;
        Ok(())
    }

    pub fn scheduled_candidate(&self, feed: &str, close: i64) -> Result<bool> {
        Ok(self.db()?.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM paused_feed_schedules WHERE feed=?1)
                AND NOT EXISTS(SELECT 1 FROM scheduled_feed_jobs
                               WHERE feed=?1 AND bucket_end_ms>=?2)
                AND NOT EXISTS(SELECT 1 FROM feed_jobs
                               WHERE feed=?1 AND state IN ('queued','running'))",
            params![feed, close],
            |row| row.get(0),
        )?)
    }

    pub fn claim_scheduled(
        &self,
        feed: &str,
        period: Period,
        close: i64,
        due: i64,
    ) -> Result<Option<Job>> {
        let mut db = self.db()?;
        let tx = db.transaction()?;
        let claimed = tx
            .query_row(
                &format!(
                    "INSERT INTO feed_jobs (feed, period, state, buckets_total, started_at)
                SELECT ?1, ?2, 'running', 1, unixepoch()
                WHERE (?1 NOT LIKE 'user-%' OR EXISTS (
                    SELECT 1 FROM user_feeds WHERE id=?1 AND enabled=1 AND deleted=0 AND keep_fresh=1
                  ))
                  AND NOT EXISTS(SELECT 1 FROM paused_feed_schedules WHERE feed=?1)
                  AND NOT EXISTS(SELECT 1 FROM scheduled_feed_jobs
                                 WHERE feed=?1 AND bucket_end_ms>=?3)
                  AND NOT EXISTS(SELECT 1 FROM feed_jobs
                                 WHERE feed=?1 AND state IN ('queued','running'))
                RETURNING {JOB_FIELDS}, ?3, ?4, 0"
                ),
                params![feed, period.to_string(), close, due],
                job,
            )
            .optional()?;
        if let Some(job) = &claimed {
            tx.execute(
                "INSERT INTO scheduled_feed_jobs (job_id, feed, bucket_end_ms, due_ms)
                 VALUES (?1, ?2, ?3, ?4)",
                params![job.id, feed, close, due],
            )?;
        }
        tx.commit()?;
        Ok(claimed)
    }

    pub fn last_scheduled_success(&self, feed: &str, now: i64) -> Result<Option<i64>> {
        Ok(self.db()?.query_row(
            "SELECT max(w.retrieved_at_ms)
             FROM scheduled_feed_jobs s
             JOIN feed_jobs j ON j.id=s.job_id
             JOIN fetched_windows w ON w.job_id=s.job_id
             WHERE s.feed=?1 AND j.state='done' AND w.end_minute * 60000=s.bucket_end_ms
               AND w.retrieved_at_ms BETWEEN s.due_ms AND ?2",
            params![feed, now],
            |row| row.get(0),
        )?)
    }

    pub fn progress(&self, id: i64, done: i64) -> Result<()> {
        transition(self.db()?.execute(
            "UPDATE feed_jobs SET buckets_done=?2 WHERE id=?1 AND state='running'
             AND ?2 BETWEEN buckets_done AND buckets_total",
            params![id, done],
        )?)
    }

    pub fn finish(&self, id: i64, error: Option<&str>, quarantined: bool) -> Result<()> {
        transition(self.db()?.execute(
            "UPDATE feed_jobs SET state=CASE
                 WHEN id IN (SELECT job_id FROM feed_job_cancellations) THEN 'cancelled'
                 WHEN ?2 IS NULL THEN 'done' ELSE 'failed' END,
             error=CASE WHEN NOT ?3 AND id IN (SELECT job_id FROM feed_job_cancellations)
                 THEN NULL ELSE ?2 END,
             quarantined=?3,
             finished_at=unixepoch() WHERE id=?1 AND state='running'
             AND (?2 IS NOT NULL OR buckets_done=buckets_total
                  OR id IN (SELECT job_id FROM feed_job_cancellations))",
            params![id, error, quarantined],
        )?)
    }

    pub fn stop_rate_limited(&self, job: &Job) -> Result<()> {
        let mut db = self.db()?;
        let tx = db.transaction()?;
        transition(tx.execute(
            "UPDATE feed_jobs SET
             state=CASE WHEN id IN (SELECT job_id FROM feed_job_cancellations) THEN 'cancelled' ELSE 'failed' END,
             error=CASE WHEN id IN (SELECT job_id FROM feed_job_cancellations) THEN NULL ELSE ?2 END,
             finished_at=unixepoch() WHERE id=?1 AND state='running'",
            params![job.id, glitch_collect::Error::RateLimited.to_string()],
        )?)?;
        tx.execute(
            "UPDATE feed_jobs SET state='cancelled', error='feed rate limited',
             finished_at=unixepoch() WHERE feed=?1 AND state='queued'",
            [&job.feed],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn check_cancel(&self, id: i64) -> Result<()> {
        if self.db()?.query_row(
            "SELECT EXISTS(SELECT 1 FROM feed_job_cancellations WHERE job_id=?1)",
            [id],
            |row| row.get::<_, bool>(0),
        )? {
            return Err("job cancellation requested".into());
        }
        Ok(())
    }

    pub fn cancel(&self, id: i64) -> Result<Cancel> {
        let db = self.db()?;
        let changed = db.execute(
            "UPDATE feed_jobs SET state='cancelled', finished_at=unixepoch()
             WHERE id=?1 AND state='queued'",
            [id],
        )?;
        if changed == 1 {
            return Ok(Cancel::Cancelled);
        }
        let state: Option<String> = db
            .query_row("SELECT state FROM feed_jobs WHERE id=?1", [id], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(match state.as_deref() {
            Some("cancelled") => Cancel::Cancelled,
            Some("running") => {
                db.execute(
                    "INSERT OR IGNORE INTO feed_job_cancellations VALUES (?1)",
                    [id],
                )?;
                Cancel::Requested
            }
            Some(_) => Cancel::Terminal,
            None => Cancel::Missing,
        })
    }

    pub fn cancel_unavailable(&self, id: i64) -> Result<()> {
        transition(self.db()?.execute(
            "UPDATE feed_jobs SET state='cancelled', error='feed declaration changed',
             finished_at=unixepoch() WHERE id=?1 AND state='running'",
            [id],
        )?)
    }

    pub fn record_window(&self, job: &Job, interval: i64, window: FetchedWindow) -> Result<()> {
        let (start, end) = Period::selection(&job.period)?.bounds();
        if interval <= 0
            || job.scheduled_bucket_end_ms.is_some_and(|close| {
                window.end.checked_mul(crate::freshness::MINUTE_MS) != Some(close)
                    || window.end.checked_sub(interval) != Some(window.start)
            })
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
        // A scheduled job keeps its own row: follow state is derived from it.
        db.execute(
            "INSERT INTO fetched_windows (job_id, start_minute, end_minute, retrieved_at_ms,
                                           source_rtt_ms, last_candle_end_ms)
             SELECT j.id, ?2, ?3, ?4, ?5, ?6 FROM feed_jobs j WHERE j.id=?1 AND j.state='running'
             AND NOT EXISTS (
                 SELECT 1 FROM fetched_windows w JOIN feed_jobs previous ON previous.id=w.job_id
                 WHERE previous.feed=j.feed AND w.start_minute=?2 AND w.end_minute=?3
                   AND w.retrieved_at_ms=?4 AND w.source_rtt_ms=?5 AND w.last_candle_end_ms IS ?6
                   AND (?7 IS NULL OR previous.id=j.id)
             )",
            params![
                job.id,
                window.start,
                window.end,
                window.retrieved_at_ms,
                window.source_rtt_ms,
                window.last_candle_end_ms,
                job.scheduled_bucket_end_ms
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
        let mut query = db.prepare(&format!(
            "SELECT {JOB_FIELDS}, s.bucket_end_ms, s.due_ms,
                    (state='running' AND id IN (SELECT job_id FROM feed_job_cancellations)) FROM feed_jobs
             LEFT JOIN (SELECT job_id, bucket_end_ms, due_ms FROM scheduled_feed_jobs) s ON s.job_id=feed_jobs.id ORDER BY id DESC"
        ))?;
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
    pub check_cancel: &'a dyn Fn() -> Result<()>,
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
            check_cancel,
            progress,
            record_window: _record_window,
        } = work;
        check_cancel()?;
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
        assert!(queue.finish(running, None, false).is_err());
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
