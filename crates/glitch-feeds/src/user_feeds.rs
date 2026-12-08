use glitch_collect::coinbase::Product;
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    Queue, Result,
    coverage::{Feed, date, valid_id},
};

pub(crate) const PREFIX: &str = "user-";
const KIND: &str = "coinbase_candles";
const PRODUCTS: [Product; 2] = [Product::Btc, Product::Eth];
const INTERVALS: [i64; 2] = [1, 60];
const EARLIEST: &str = "2020-01-01";
const CAPACITY: i64 = 16;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Create {
    id: String,
    connector: String,
    instrument: Product,
    interval_minutes: i64,
    start: String,
}

impl Create {
    pub fn valid(&self) -> bool {
        self.connector == KIND
            && self.id.starts_with(PREFIX)
            && self.id.len() > PREFIX.len()
            && valid_id(&self.id)
            && PRODUCTS.contains(&self.instrument)
            && INTERVALS.contains(&self.interval_minutes)
            && self.start.as_str() >= EARLIEST
            && date(&self.start).is_ok()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Edit {
    pub enabled: bool,
}

pub(crate) fn connectors() -> Value {
    json!({"connectors": [{
        "kind": KIND,
        "label": "Coinbase Exchange",
        "endpoint": "https://api.exchange.coinbase.com",
        "dataset": "candles",
        "terms_notice": null,
        "params_schema": {
            "type": "object",
            "additionalProperties": false,
            "required": ["id", "connector", "instrument", "interval_minutes", "start"],
            "properties": {
                "id": {"type": "string", "pattern": r"^user-[a-z0-9\-]{1,75}$"},
                "connector": {"const": KIND},
                "instrument": {"type": "string", "enum": PRODUCTS},
                "interval_minutes": {"type": "integer", "enum": INTERVALS},
                "start": {"type": "string", "format": "date", "minimum_date": EARLIEST}
            }
        }
    }]})
}

pub(crate) enum Mutation {
    Applied,
    Conflict,
    Missing,
}

pub(crate) struct UserFeed {
    pub feed: Feed,
    pub enabled: bool,
}

impl Queue {
    pub fn user_feeds(&self) -> Result<Vec<UserFeed>> {
        let db = self.db()?;
        let mut query = db.prepare(
            "SELECT id, instrument, interval_minutes, start, enabled
             FROM user_feeds WHERE deleted=0 ORDER BY id",
        )?;
        let rows = query.query_map([], |row| {
            Ok(UserFeed {
                feed: Feed::user_coinbase(row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?),
                enabled: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn create_user_feed(&self, input: &Create) -> Result<Mutation> {
        let inserted = self.db()?.execute(
            "INSERT INTO user_feeds (id, connector, instrument, interval_minutes, start)
             SELECT ?1, ?2, ?3, ?4, ?5 WHERE
                 (SELECT count(*) FROM user_feeds WHERE deleted=0) < ?6
             ON CONFLICT(id) DO NOTHING",
            params![
                input.id,
                input.connector,
                input.instrument.id(),
                input.interval_minutes,
                input.start,
                CAPACITY
            ],
        )?;
        Ok(if inserted == 1 {
            Mutation::Applied
        } else {
            Mutation::Conflict
        })
    }

    pub fn change_user_feed(&self, id: &str, enabled: Option<bool>) -> Result<Mutation> {
        let mut db = self.db()?;
        let tx = db.transaction()?;
        let exists = tx
            .query_row(
                "SELECT 1 FROM user_feeds WHERE id=?1 AND deleted=0",
                [id],
                |_| Ok(()),
            )
            .optional()?;
        if exists.is_none() {
            return Ok(Mutation::Missing);
        }
        let stopping = enabled != Some(true);
        if stopping {
            let running: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM feed_jobs WHERE feed=?1 AND state='running')",
                [id],
                |row| row.get(0),
            )?;
            if running {
                return Ok(Mutation::Conflict);
            }
            tx.execute(
                "UPDATE feed_jobs SET state='cancelled', error='feed disabled or removed',
                 finished_at=unixepoch() WHERE feed=?1 AND state='queued'",
                [id],
            )?;
        }
        tx.execute(
            "UPDATE user_feeds SET enabled=?2, deleted=?3 WHERE id=?1",
            params![id, enabled.unwrap_or(false), enabled.is_none()],
        )?;
        tx.commit()?;
        Ok(Mutation::Applied)
    }
}
