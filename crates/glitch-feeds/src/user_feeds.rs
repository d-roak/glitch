use glitch_collect::binance::{SPOT_SYMBOL_PATTERN, valid_spot_symbol};
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    Queue, Result,
    coverage::{Feed, date, valid_id},
};

pub(crate) const PREFIX: &str = "user-";
pub(crate) const COINBASE: &str = "coinbase_candles";
pub(crate) const BINANCE: &str = "binance_klines";
const BINANCE_TERMS: &str = "binance-vision-v1";
const CAPACITY: i64 = 16;

struct Connector {
    kind: &'static str,
    label: &'static str,
    endpoint: &'static str,
    instrument: Instrument,
    intervals: &'static [i64],
    earliest: &'static str,
    terms: Option<&'static str>,
}

enum Instrument {
    Listed(&'static [&'static str]),
    BinanceSpot,
}

impl Instrument {
    fn accepts(&self, symbol: &str) -> bool {
        match self {
            Self::Listed(symbols) => symbols.contains(&symbol),
            Self::BinanceSpot => valid_spot_symbol(symbol),
        }
    }

    fn schema(&self) -> Value {
        match self {
            Self::Listed(symbols) => json!({"type": "string", "enum": symbols}),
            Self::BinanceSpot => json!({"type": "string", "pattern": SPOT_SYMBOL_PATTERN}),
        }
    }
}

const CONNECTORS: &[Connector] = &[
    Connector {
        kind: COINBASE,
        label: "Coinbase Exchange",
        endpoint: "https://api.exchange.coinbase.com",
        instrument: Instrument::Listed(&["BTC-USD", "ETH-USD"]),
        intervals: &[1, 60],
        earliest: "2020-01-01",
        terms: None,
    },
    Connector {
        kind: BINANCE,
        label: "Binance Spot",
        endpoint: "https://data.binance.vision",
        instrument: Instrument::BinanceSpot,
        intervals: &[1, 5, 15, 60, 240, 1440],
        earliest: "2017-08-18",
        terms: Some(BINANCE_TERMS),
    },
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Create {
    id: String,
    connector: String,
    instrument: String,
    interval_minutes: i64,
    start: String,
    terms_acceptance: Option<String>,
}

impl Create {
    pub fn valid(&self) -> bool {
        CONNECTORS.iter().any(|connector| {
            self.connector == connector.kind
                && self.id.starts_with(PREFIX)
                && self.id.len() > PREFIX.len()
                && valid_id(&self.id)
                && connector.instrument.accepts(&self.instrument)
                && connector.intervals.contains(&self.interval_minutes)
                && self.start.as_str() >= connector.earliest
                && date(&self.start).is_ok()
                && self.terms_acceptance.as_deref() == connector.terms
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Edit {
    pub enabled: bool,
}

pub(crate) fn connectors() -> Value {
    let connectors: Vec<_> = CONNECTORS.iter().map(|connector| {
        let terms_notice = connector.terms.map(|version| json!({
            "version": version,
            "text": "Binance Vision data is for specified noncommercial uses. Review the dataset license and Binance Terms of Use before collecting data.",
            "url": "https://github.com/binance/binance-public-data/blob/master/TERMS_AND_CONDITIONS.md"
        }));
        let mut required = vec!["id", "connector", "instrument", "interval_minutes", "start"];
        let mut properties = serde_json::Map::from_iter([
            ("id".into(), json!({"type": "string", "pattern": r"^user-[a-z0-9\-]{1,75}$"})),
            ("connector".into(), json!({"const": connector.kind})),
            ("instrument".into(), connector.instrument.schema()),
            ("interval_minutes".into(), json!({"type": "integer", "enum": connector.intervals})),
            ("start".into(), json!({"type": "string", "format": "date", "minimum_date": connector.earliest})),
        ]);
        if let Some(version) = connector.terms {
            required.push("terms_acceptance");
            drop(properties.insert("terms_acceptance".into(), json!({"const": version})));
        }
        json!({
            "kind": connector.kind,
            "label": connector.label,
            "endpoint": connector.endpoint,
            "dataset": "candles",
            "terms_notice": terms_notice,
            "params_schema": {
                "type": "object",
                "additionalProperties": false,
                "required": required,
                "properties": properties
            }
        })
    }).collect();
    json!({"connectors": connectors})
}

pub(crate) fn migrate(db: &mut rusqlite::Connection) -> Result<()> {
    let tx = db.transaction()?;
    let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version >= 1 {
        tx.commit()?;
        return Ok(());
    }
    let has_terms: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('user_feeds') WHERE name='terms_acceptance')",
        [], |row| row.get(0),
    )?;
    tx.execute_batch(
        "
            CREATE TABLE user_feeds_next (
                id TEXT PRIMARY KEY NOT NULL,
                connector TEXT NOT NULL,
                instrument TEXT NOT NULL,
                interval_minutes INTEGER NOT NULL,
                start TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0, 1)),
                deleted INTEGER NOT NULL DEFAULT 0 CHECK(deleted IN (0, 1)),
                terms_acceptance TEXT,
                CHECK(
                    (connector='coinbase_candles' AND instrument IN ('BTC-USD','ETH-USD')
                       AND interval_minutes IN (1,60) AND terms_acceptance IS NULL)
                    OR
                    (connector='binance_klines' AND length(instrument) BETWEEN 2 AND 32
                       AND instr(instrument, char(0))=0 AND instrument NOT GLOB '*[^A-Z0-9]*'
                       AND interval_minutes IN (1,5,15,60,240,1440)
                       AND terms_acceptance IS 'binance-vision-v1')
                )
            ) STRICT;
        ",
    )?;
    let terms = if has_terms {
        "terms_acceptance"
    } else {
        "NULL"
    };
    tx.execute_batch(&format!(
        "INSERT INTO user_feeds_next (id, connector, instrument, interval_minutes, start, enabled, deleted, terms_acceptance)
         SELECT id, connector, instrument, interval_minutes, start, enabled, deleted, {terms} FROM user_feeds;
         DROP TABLE user_feeds;
         ALTER TABLE user_feeds_next RENAME TO user_feeds;"
    ))?;
    tx.pragma_update(None, "user_version", 1)?;
    tx.commit()?;
    Ok(())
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
            "SELECT id, instrument, interval_minutes, start, enabled, connector
             FROM user_feeds WHERE deleted=0 ORDER BY id",
        )?;
        let rows = query.query_map([], |row| {
            Ok(UserFeed {
                feed: Feed::managed_candles(
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get::<_, String>(5)? == BINANCE,
                ),
                enabled: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn create_user_feed(&self, input: &Create) -> Result<Mutation> {
        let inserted = self.db()?.execute(
            "INSERT INTO user_feeds (id, connector, instrument, interval_minutes, start, terms_acceptance)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6 WHERE
                 (SELECT count(*) FROM user_feeds WHERE deleted=0) < ?7
             ON CONFLICT(id) DO NOTHING",
            params![
                input.id,
                input.connector,
                input.instrument,
                input.interval_minutes,
                input.start,
                input.terms_acceptance,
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
