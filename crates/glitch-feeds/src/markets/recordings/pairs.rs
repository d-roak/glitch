//! Markets pairs served from the live WebSocket recording archive.
//!
//! Every `real = true` instrument in the live-sources file becomes one order-book
//! venue of a pair grouped by base asset. Responses reuse the Markets wire formats,
//! read the archive through short read-only transactions while `serve` keeps
//! appending to it, and never fall back to mock data.

use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    path::{Path, PathBuf},
};

use glitch_collect::binance::USD_M_SYMBOLS;
use glitch_num::Dec;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, params};
use serde_json::{Value, json};

use super::{
    ARCHIVE, Event, HOUR, Record, SCHEMA, Sources, WireLevel, recording_level, recording_price,
};
use crate::{
    Result,
    http::{Response, error},
    markets::{
        Book, Candle, Level, MINUTE, Quote, RETENTION, STALE_AFTER, Side, Trade, bounded_decimal,
        candle_interval, depth_levels, freshness, quote, quote_query, ranking_row, reference_view,
        sample_times, text,
    },
};

/// Trades per response: the newest prints, like the live poller's latest page.
const TRADE_ROWS: i64 = 50;
/// Appended to the catalog comparison note whenever recorded pairs are listed.
pub(crate) const COMPARISON: &str = "Recorded pairs group USD, USDC and USDT quotes by base asset without currency conversion; spot and perpetual are distinct instruments; quotes use book prices before fees";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Instrument {
    Spot,
    Perpetual,
}

impl Instrument {
    fn label(self) -> &'static str {
        match self {
            Self::Spot => "spot",
            Self::Perpetual => "perpetual",
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Self::Spot => "spot",
            Self::Perpetual => "perp",
        }
    }
}

/// One configured instrument, before venue IDs are assigned within its pair.
#[derive(Clone)]
struct Listing {
    pair: String,
    base: String,
    class: &'static str,
    source: String,
    display: &'static str,
    symbol: String,
    instrument: Instrument,
    quote: &'static str,
    /// Only Hyperliquid's `activeAssetCtx` stream records mark and funding.
    context: bool,
}

fn usd_quote(symbol: &str) -> Option<(&str, &'static str)> {
    ["USDC", "USDT"]
        .into_iter()
        .find_map(|quote| symbol.strip_suffix(quote).map(|base| (base, quote)))
}

/// Maps a configured instrument to its pair. The live-sources loader already
/// limits instruments to the checked-in allowlist; anything this table does not
/// know is a startup error, never a guess.
fn describe(source: &str, symbol: &str) -> Result<Listing> {
    let unknown = || format!("no Markets pair mapping for recorded {source} {symbol}");
    let (base, class, display, instrument, quote) = match source {
        "hyperliquid" => match symbol.strip_prefix("xyz:") {
            Some(base) => (base, "rwa", "Hyperliquid", Instrument::Perpetual, "USD"),
            None => (
                symbol,
                "crypto",
                "Hyperliquid",
                Instrument::Perpetual,
                "USD",
            ),
        },
        "binance" => {
            let (base, quote) = usd_quote(symbol).ok_or_else(unknown)?;
            // The stream adapter routes these symbols to USD-M futures.
            let instrument = if USD_M_SYMBOLS.contains(&symbol) {
                Instrument::Perpetual
            } else {
                Instrument::Spot
            };
            (base, "crypto", "Binance", instrument, quote)
        }
        "coinbase" => match symbol.split_once('-') {
            Some((base, "USD")) => (base, "crypto", "Coinbase", Instrument::Spot, "USD"),
            _ => return Err(unknown().into()),
        },
        "bitget" => {
            let (native, instrument) = symbol
                .strip_suffix("-PERP")
                .map_or((symbol, Instrument::Spot), |native| {
                    (native, Instrument::Perpetual)
                });
            let (base, quote) = usd_quote(native).ok_or_else(unknown)?;
            (base, "crypto", "Bitget", instrument, quote)
        }
        _ => return Err(unknown().into()),
    };
    if base.is_empty() || base.len() > 64 || !base.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        return Err(unknown().into());
    }
    let pair = match class {
        "rwa" => format!("xyz-{base}-USD"),
        _ => format!("{base}-USD"),
    };
    Ok(Listing {
        pair,
        base: base.into(),
        class,
        source: source.into(),
        display,
        symbol: symbol.into(),
        instrument,
        quote,
        context: source == "hyperliquid",
    })
}

struct Venue {
    id: String,
    name: String,
    listing: Listing,
}

impl Venue {
    fn metadata(&self) -> Value {
        json!({
            "id": self.id, "name": self.name, "kind": "clob", "symbol": self.listing.symbol,
            "instrument": self.listing.instrument.label(),
            "native_quote_currency": self.listing.quote,
            // Recorded venues serve book, trades and quotes even when archives are attached,
            // so the dashboard must not treat an attached archive as "archive only".
            "live": true,
        })
    }
}

struct Pair {
    base: String,
    class: &'static str,
    venues: Vec<Venue>,
    /// Index of the venue whose midpoint anchors quotes and depth.
    reference: usize,
}

/// The web client and router accept these IDs as one URL segment.
fn valid_segment(id: &str) -> bool {
    id.len() <= 128
        && id
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
}

fn distinct<T: Ord>(values: impl Iterator<Item = T>, count: usize) -> bool {
    values.collect::<BTreeSet<_>>().len() == count
}

impl Pair {
    fn build(id: &str, listings: Vec<Listing>) -> Result<Self> {
        let mut venues: Vec<Venue> = Vec::with_capacity(listings.len());
        for listing in &listings {
            let siblings = || listings.iter().filter(|item| item.source == listing.source);
            let count = siblings().count();
            // One instrument keeps the bare venue name. Several get the field that
            // tells them apart: native quote first, then spot versus perpetual.
            let (venue_id, name) = if count == 1 {
                (listing.source.clone(), listing.display.to_owned())
            } else if distinct(siblings().map(|item| item.quote), count) {
                (
                    format!("{}-{}", listing.source, listing.quote.to_ascii_lowercase()),
                    format!(
                        "{} {} {}",
                        listing.display,
                        listing.instrument.label(),
                        listing.quote
                    ),
                )
            } else if distinct(siblings().map(|item| item.instrument), count) {
                (
                    format!("{}-{}", listing.source, listing.instrument.suffix()),
                    format!(
                        "{} {} {}",
                        listing.display,
                        listing.instrument.label(),
                        listing.quote
                    ),
                )
            } else {
                return Err(format!(
                    "recorded {} instruments in {id} cannot be told apart",
                    listing.source
                )
                .into());
            };
            if !valid_segment(&venue_id) || venues.iter().any(|venue| venue.id == venue_id) {
                return Err(
                    format!("invalid or repeated recorded venue {venue_id} in {id}").into(),
                );
            }
            venues.push(Venue {
                id: venue_id,
                name,
                listing: listing.clone(),
            });
        }
        // Prefer a USD spot book, then any USD book, so USDC and USDT books are
        // measured against a USD midpoint rather than against each other.
        let usd = |item: &&Venue| item.listing.quote == "USD";
        let reference = venues
            .iter()
            .position(|item| usd(&item) && item.listing.instrument == Instrument::Spot)
            .or_else(|| venues.iter().position(|item| usd(&item)))
            .unwrap_or(0);
        let first = venues.first().ok_or("recorded pair without venues")?;
        Ok(Self {
            base: first.listing.base.clone(),
            class: first.listing.class,
            reference,
            venues,
        })
    }

    fn metadata(&self, id: &str) -> Value {
        json!({
            "pair": id, "base": self.base, "quote": "USD", "class": self.class,
            "venues": self.venues.iter().map(Venue::metadata).collect::<Vec<_>>(),
        })
    }
}

/// Recorded instruments grouped into Markets pairs, served from the archive.
pub(crate) struct RecordedMarkets {
    root: PathBuf,
    retention_ms: i64,
    pairs: BTreeMap<String, Pair>,
}

impl RecordedMarkets {
    /// Returns `None` when no venue streams in real mode.
    pub(crate) fn new(root: &Path, sources: &Sources) -> Result<Option<Self>> {
        let mut grouped = BTreeMap::<String, Vec<Listing>>::new();
        for (source, config) in sources.venues.iter().filter(|(_, config)| config.real) {
            for symbol in &config.instruments {
                let listing = describe(source, symbol)?;
                grouped
                    .entry(listing.pair.clone())
                    .or_default()
                    .push(listing);
            }
        }
        let mut pairs = BTreeMap::new();
        for (id, listings) in grouped {
            if !valid_segment(&id) {
                return Err(format!("invalid recorded pair {id}").into());
            }
            let pair = Pair::build(&id, listings)?;
            drop(pairs.insert(id, pair));
        }
        Ok((!pairs.is_empty()).then(|| Self {
            root: root.to_path_buf(),
            retention_ms: sources.recording.retention_hours * HOUR,
            pairs,
        }))
    }

    pub(crate) fn serves(&self, pair: &str) -> bool {
        self.pairs.contains_key(pair)
    }

    pub(crate) fn catalog(&self) -> Vec<Value> {
        self.pairs
            .iter()
            .map(|(id, pair)| pair.metadata(id))
            .collect()
    }

    /// Returns `None` for a pair this archive does not serve, so other sources can answer.
    pub(crate) fn route(&self, path: &str, query: &str, now: i64) -> Result<Option<Response>> {
        let Some((id, rest)) = path
            .strip_prefix("/api/markets/")
            .and_then(|route| route.split_once('/'))
        else {
            return Ok(None);
        };
        let Some(pair) = self.pairs.get(id) else {
            return Ok(None);
        };
        let segments = rest.split('/').collect::<Vec<_>>();
        let mut value = match segments.as_slice() {
            ["quotes"] => {
                let Some((size, window)) = quote_query(query) else {
                    return Ok(Some(error(
                        400,
                        "expected positive base size and window=5m,15m,1h,4h,24h",
                    )));
                };
                self.read(now, |archive| archive.quotes(id, pair, size, window))?
            }
            ["depth"] if query.is_empty() => self.read(now, |archive| archive.depth(id, pair))?,
            ["depth"] => return Ok(Some(error(400, "depth does not accept query parameters"))),
            ["venues", venue, resource] => {
                let Some(venue) = pair.venues.iter().find(|item| item.id == *venue) else {
                    return Ok(Some(error(404, "unknown market venue")));
                };
                match *resource {
                    "book" if query.is_empty() => {
                        self.read(now, |archive| archive.stream(venue).book())?
                    }
                    "trades" if query.is_empty() => {
                        self.read(now, |archive| archive.stream(venue).trades())?
                    }
                    "stats" if query.is_empty() => {
                        self.read(now, |archive| archive.stream(venue).stats(venue))?
                    }
                    "candles" => {
                        let Some(interval) =
                            query.strip_prefix("interval=").and_then(candle_interval)
                        else {
                            return Ok(Some(error(400, "expected interval=5m,15m,1h,4h")));
                        };
                        self.read(now, |archive| archive.stream(venue).candles(interval))?
                    }
                    "book" | "trades" | "stats" => {
                        return Ok(Some(error(
                            400,
                            "resource does not accept query parameters",
                        )));
                    }
                    _ => return Ok(Some(error(404, "unknown market resource"))),
                }
            }
            _ => return Ok(Some(error(404, "unknown market route"))),
        };
        let fields = value
            .as_object_mut()
            .ok_or("expected market response object")?;
        drop(fields.insert("mock".into(), json!(false)));
        Ok(Some((200, value)))
    }

    /// One read transaction per response. The recorder appends concurrently, so
    /// the archive opens read-only and the transaction ends with the response.
    fn read(&self, now: i64, view: impl FnOnce(&Archive<'_>) -> Result<Value>) -> Result<Value> {
        let path = self.root.join(ARCHIVE);
        let connection = match path.symlink_metadata() {
            Ok(_) => Connection::open_with_flags(
                path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )?,
            Err(failure) if failure.kind() == std::io::ErrorKind::NotFound => {
                // Before the first append there is no file: read an empty archive.
                let empty = Connection::open_in_memory()?;
                empty.execute_batch(SCHEMA)?;
                empty
            }
            Err(failure) => return Err(failure.into()),
        };
        let tx = connection.unchecked_transaction()?;
        view(&Archive {
            tx: &tx,
            now,
            floor: now.saturating_sub(self.retention_ms),
        })
    }
}

struct Archive<'a> {
    tx: &'a Transaction<'a>,
    now: i64,
    floor: i64,
}

impl<'a> Archive<'a> {
    fn stream(&'a self, venue: &'a Venue) -> Stream<'a> {
        Stream {
            tx: self.tx,
            source: &venue.listing.source,
            symbol: &venue.listing.symbol,
            now: self.now,
            floor: self.floor,
        }
    }

    fn fee() -> Value {
        json!({"kind": "excluded", "label": "Book prices before fees: no fee is configured for recorded venues"})
    }

    /// The reference venue's latest book midpoint, or `None` when it has no book.
    fn reference(&self, pair: &Pair) -> Result<(Option<Dec>, Value)> {
        let venue = pair
            .venues
            .get(pair.reference)
            .ok_or("missing reference venue")?;
        let stream = self.stream(venue);
        Ok(match stream.latest_book(self.now)? {
            Some(latest) => {
                let mid = latest.book.mid()?;
                let mut view = reference_view(&venue.id, &latest.book, mid, self.now);
                drop(
                    view.as_object_mut()
                        .ok_or("expected reference object")?
                        .insert("status".into(), json!(latest.status)),
                );
                (Some(mid), view)
            }
            None => (None, json!({"venue": venue.id, "status": "missing"})),
        })
    }

    fn quotes(&self, id: &str, pair: &Pair, size: Dec, window: i64) -> Result<Value> {
        let minute = self.now / MINUTE * MINUTE;
        let samples = sample_times(minute, window).collect::<Vec<_>>();
        let first = samples.first().copied().unwrap_or(minute);
        let (mid, reference) = self.reference(pair)?;
        let reference_ok = reference.get("status") == Some(&json!("ok"));
        let one = Dec::parse("1")?;
        let mut venues = Vec::with_capacity(pair.venues.len());
        let mut ranking = Vec::new();
        for venue in &pair.venues {
            let stream = self.stream(venue);
            // A book older than the stale threshold before the first sample could
            // only report stale, so the lookback stops there and reports missing.
            let lookback = first.saturating_sub(STALE_AFTER).max(self.floor);
            let books = stream.receipts("book", lookback)?;
            let gaps = stream.receipts("gap", lookback)?;
            let mut decoded = BTreeMap::<i64, Book>::new();
            let mut points = Vec::with_capacity(samples.len());
            let mut status = "missing";
            for &sample in &samples {
                let as_of = if sample == minute { self.now } else { sample };
                let index = books.partition_point(|(_, received)| *received <= as_of);
                let Some(&(book_id, _)) = index.checked_sub(1).and_then(|at| books.get(at)) else {
                    status = "missing";
                    points.push(json!({"sample_time_ms": sample,
                        "bid": {"status": "missing"}, "ask": {"status": "missing"}}));
                    continue;
                };
                let book = match decoded.entry(book_id) {
                    Entry::Occupied(slot) => slot.into_mut(),
                    Entry::Vacant(slot) => slot.insert(book(&stream.record(book_id)?)?),
                };
                // A gap after the book means the venue's book was no longer being followed.
                status = if gaps
                    .iter()
                    .any(|(gap, received)| *gap > book_id && *received <= as_of)
                {
                    "stale"
                } else {
                    freshness(book.source_time_ms, as_of)
                };
                let (bid, ask) = if status == "ok" {
                    (quote(&book.bids, size, one)?, quote(&book.asks, size, one)?)
                } else {
                    (Quote::Unavailable(status), Quote::Unavailable(status))
                };
                if sample == minute
                    && reference_ok
                    && let (
                        Some(mid),
                        Quote::Priced { net: bid, .. },
                        Quote::Priced { net: ask, .. },
                    ) = (mid, &bid, &ask)
                {
                    ranking.push(ranking_row(
                        &venue.id,
                        book.source_time_ms,
                        *bid,
                        *ask,
                        mid,
                    )?);
                }
                points.push(json!({
                    "sample_time_ms": sample, "source_time_ms": book.source_time_ms,
                    "time_basis": book.time_basis, "bid": bid.view(), "ask": ask.view(),
                }));
            }
            venues.push(
                json!({"venue": venue.id, "fee": Self::fee(), "status": status, "points": points}),
            );
        }
        ranking.sort_by(|(left, _), (right, _)| left.compare(right));
        let ranking = ranking.into_iter().map(|(_, row)| row).collect::<Vec<_>>();
        Ok(json!({
            "pair": id, "size": text(size), "window_ms": window,
            "status": if mid.is_some() { "ok" } else { "missing" },
            "reference_mid": reference, "venues": venues, "ranking": ranking,
        }))
    }

    fn depth(&self, id: &str, pair: &Pair) -> Result<Value> {
        let (mid, reference) = self.reference(pair)?;
        let mut venues = Vec::with_capacity(pair.venues.len());
        for venue in &pair.venues {
            let latest = self.stream(venue).latest_book(self.now)?;
            venues.push(match (latest, mid) {
                (Some(latest), Some(mid)) => json!({
                    "venue": venue.id, "status": latest.status,
                    "source_time_ms": latest.book.source_time_ms, "time_basis": latest.book.time_basis,
                    "fee": Self::fee(), "bids": depth_levels(&latest.book.bids, mid)?,
                    "asks": depth_levels(&latest.book.asks, mid)?,
                }),
                _ => json!({"venue": venue.id, "status": "missing", "fee": Self::fee(),
                    "bids": [], "asks": []}),
            });
        }
        Ok(json!({
            "pair": id, "status": if mid.is_some() { "ok" } else { "missing" },
            "reference_mid": reference, "venues": venues,
        }))
    }
}

struct LatestBook {
    book: Book,
    status: &'static str,
    received_ms: i64,
}

/// One trade print. Some venues do not report the aggressor side.
struct Print {
    id: i64,
    time: i64,
    basis: &'static str,
    side: Option<Side>,
    level: Level,
}

impl Print {
    fn parse(record: &Record) -> Result<Self> {
        let Event::Trade {
            id,
            side,
            price,
            size,
        } = &record.event
        else {
            return Err("expected a recorded trade".into());
        };
        if *id < 0 {
            return Err("negative trade ID".into());
        }
        let (time, basis) = record.source();
        Ok(Self {
            id: *id,
            time,
            basis,
            side: *side,
            level: recording_level(price, size)?,
        })
    }
}

fn book(record: &Record) -> Result<Book> {
    let Event::Book { bids, asks } = &record.event else {
        return Err("expected a recorded book".into());
    };
    let levels = |rows: &[WireLevel]| -> Result<Vec<Level>> {
        rows.iter()
            .map(|row| recording_level(&row.price, &row.size))
            .collect()
    };
    let (time, basis) = record.source();
    Book::new(time, basis, levels(bids)?, levels(asks)?)
}

/// Receipt span of a stream and the intervals a gap may have lost.
struct Coverage {
    first: i64,
    last: i64,
    outages: Vec<(i64, i64)>,
}

impl Coverage {
    /// True when the stream was recording from `start` through `end` without a gap.
    fn complete(&self, start: i64, end: i64) -> bool {
        self.first <= start
            && self.last >= end
            && !self
                .outages
                .iter()
                .any(|(lost, resumed)| *lost < end && *resumed > start)
    }
}

struct Stream<'a> {
    tx: &'a Transaction<'a>,
    source: &'a str,
    symbol: &'a str,
    now: i64,
    floor: i64,
}

impl Stream<'_> {
    fn record(&self, id: i64) -> Result<Record> {
        let payload: Vec<u8> = self.tx.query_row(
            "SELECT payload FROM recording WHERE id=?1 AND venue=?2 AND instrument=?3",
            params![id, self.source, self.symbol],
            |row| row.get(0),
        )?;
        Ok(serde_json::from_slice(&payload)?)
    }

    fn latest(&self, kind: &str, as_of: i64) -> Result<Option<(i64, Record)>> {
        let row: Option<(i64, Vec<u8>)> = self
            .tx
            .query_row(
                "SELECT id, payload FROM recording WHERE venue=?1 AND instrument=?2 AND kind=?3
                 AND received_ms BETWEEN ?4 AND ?5 ORDER BY id DESC LIMIT 1",
                params![self.source, self.symbol, kind, self.floor, as_of],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        row.map(|(id, payload)| Ok((id, serde_json::from_slice(&payload)?)))
            .transpose()
    }

    /// IDs and receipt times of one kind since `from`, oldest first.
    fn receipts(&self, kind: &str, from: i64) -> Result<Vec<(i64, i64)>> {
        let mut statement = self.tx.prepare(
            "SELECT id, received_ms FROM recording WHERE venue=?1 AND instrument=?2 AND kind=?3
             AND received_ms BETWEEN ?4 AND ?5 ORDER BY id",
        )?;
        let rows = statement.query_map(
            params![self.source, self.symbol, kind, from, self.now],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn prints(&self, from: i64, limit: i64) -> Result<Vec<Print>> {
        let mut statement = self.tx.prepare(
            "SELECT payload FROM recording WHERE venue=?1 AND instrument=?2 AND kind='trade'
             AND received_ms BETWEEN ?3 AND ?4 ORDER BY id DESC LIMIT ?5",
        )?;
        let rows = statement.query_map(
            params![self.source, self.symbol, from, self.now, limit],
            |row| row.get::<_, Vec<u8>>(0),
        )?;
        let mut prints = rows
            .map(|payload| Print::parse(&serde_json::from_slice(&payload?)?))
            .collect::<Result<Vec<_>>>()?;
        prints.sort_unstable_by_key(|print| (print.time, print.id));
        Ok(prints)
    }

    /// The newest record of any kind is a gap: the stream is reconnecting or stopped.
    fn interrupted(&self) -> Result<bool> {
        let kind: Option<String> = self
            .tx
            .query_row(
                "SELECT kind FROM recording WHERE venue=?1 AND instrument=?2
                 AND received_ms <= ?3 ORDER BY id DESC LIMIT 1",
                params![self.source, self.symbol, self.now],
                |row| row.get(0),
            )
            .optional()?;
        Ok(kind.as_deref() == Some("gap"))
    }

    fn status(&self, source_time: i64) -> Result<&'static str> {
        Ok(if self.interrupted()? {
            "stale"
        } else {
            freshness(source_time, self.now)
        })
    }

    fn latest_book(&self, as_of: i64) -> Result<Option<LatestBook>> {
        let Some((id, record)) = self.latest("book", as_of)? else {
            return Ok(None);
        };
        let book = book(&record)?;
        let broken: bool = self.tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM recording WHERE venue=?1 AND instrument=?2
             AND kind='gap' AND id > ?3 AND received_ms <= ?4)",
            params![self.source, self.symbol, id, as_of],
            |row| row.get(0),
        )?;
        // After a gap the recorder resubscribes for a fresh snapshot, so the
        // earlier book no longer reflects the venue.
        let status = if broken {
            "stale"
        } else {
            freshness(book.source_time_ms, as_of)
        };
        Ok(Some(LatestBook {
            book,
            status,
            received_ms: record.received_ms,
        }))
    }

    fn book(&self) -> Result<Value> {
        let Some(latest) = self.latest_book(self.now)? else {
            return Ok(json!({"status": "missing"}));
        };
        let mut view = latest.book.view(self.now)?;
        let fields = view.as_object_mut().ok_or("expected book object")?;
        drop(fields.insert("status".into(), json!(latest.status)));
        drop(fields.insert("received_at_ms".into(), json!(latest.received_ms)));
        Ok(view)
    }

    fn trades(&self) -> Result<Value> {
        let prints = self.prints(self.floor, TRADE_ROWS)?;
        let Some(newest) = prints.last() else {
            return Ok(json!({"status": "missing", "coverage": "recorded_stream", "trades": []}));
        };
        // The dashboard contract requires a side. Prints without one are counted,
        // not assigned a side.
        let rows = prints
            .iter()
            .filter_map(|print| {
                print.side.map(|side| {
                    Trade {
                        id: print.id,
                        source_time_ms: print.time,
                        side,
                        level: print.level,
                    }
                    .view()
                })
            })
            .collect::<Vec<_>>();
        Ok(json!({
            "status": self.status(newest.time)?, "coverage": "recorded_stream",
            "source_time_ms": newest.time, "time_basis": newest.basis,
            "omitted_unknown_side": prints.len() - rows.len(), "trades": rows,
        }))
    }

    fn coverage(&self) -> Result<Option<Coverage>> {
        let edge = |order: &str| -> Result<Option<i64>> {
            Ok(self
                .tx
                .query_row(
                    &format!(
                        "SELECT received_ms FROM recording WHERE venue=?1 AND instrument=?2
                         AND received_ms <= ?3 ORDER BY id {order} LIMIT 1"
                    ),
                    params![self.source, self.symbol, self.now],
                    |row| row.get(0),
                )
                .optional()?)
        };
        let (Some(first), Some(last)) = (edge("ASC")?, edge("DESC")?) else {
            return Ok(None);
        };
        let mut outages = Vec::new();
        for (gap, _) in self.receipts("gap", i64::MIN)? {
            let neighbor = |comparison: &str, order: &str| -> Result<Option<i64>> {
                Ok(self
                    .tx
                    .query_row(
                        &format!(
                            "SELECT received_ms FROM recording WHERE venue=?1 AND instrument=?2
                             AND kind != 'gap' AND id {comparison} ?3 AND received_ms <= ?4
                             ORDER BY id {order} LIMIT 1"
                        ),
                        params![self.source, self.symbol, gap, self.now],
                        |row| row.get(0),
                    )
                    .optional()?)
            };
            // Anything after the last record before a gap, up to the first record
            // after it, may be lost.
            outages.push((
                neighbor("<", "DESC")?.unwrap_or(i64::MIN),
                neighbor(">", "ASC")?.unwrap_or(i64::MAX),
            ));
        }
        Ok(Some(Coverage {
            first,
            last,
            outages,
        }))
    }

    fn candles(&self, interval: i64) -> Result<Value> {
        let floor = self.now - RETENTION;
        let start = (floor + interval - 1).div_euclid(interval) * interval;
        let end = self.now / interval * interval;
        let coverage = self.coverage()?;
        let mut buckets = BTreeMap::<i64, Candle>::new();
        let mut basis = "venue";
        if coverage.is_some() {
            for print in self.prints(floor, i64::MAX)? {
                if !(start..end).contains(&print.time) {
                    continue;
                }
                let bucket = print.time / interval * interval;
                basis = print.basis;
                match buckets.entry(bucket) {
                    Entry::Vacant(slot) => {
                        let _candle = slot.insert(Candle::new(bucket, print.time, print.level));
                    }
                    Entry::Occupied(mut slot) => slot.get_mut().add(print.time, print.level)?,
                }
            }
        }
        let mut rows = Vec::new();
        let mut latest = None;
        let mut bucket = start;
        while bucket < end {
            // A candle is only drawn for a bucket the stream recorded end to end:
            // a partial bucket would show a wrong open, high, low or volume.
            let complete = coverage
                .as_ref()
                .is_some_and(|coverage| coverage.complete(bucket, bucket + interval));
            rows.push(match (complete, buckets.get(&bucket)) {
                (true, Some(candle)) => {
                    latest = Some(candle.source_time_ms);
                    candle.view(interval)
                }
                (true, None) => json!({"start_ms": bucket, "end_ms": bucket + interval,
                    "status": "missing", "reason": "no_trades"}),
                (false, _) => json!({"start_ms": bucket, "end_ms": bucket + interval,
                    "status": "missing", "reason": "incomplete_coverage"}),
            });
            bucket += interval;
        }
        let status = match (latest, &coverage) {
            (Some(_), Some(coverage)) => self.status(coverage.last)?,
            _ => "missing",
        };
        Ok(json!({
            "status": status, "interval_ms": interval, "source_time_ms": latest,
            "time_basis": basis, "candles": rows,
        }))
    }

    fn stats(&self, venue: &Venue) -> Result<Value> {
        let unsupported = json!({"status": "not_supported"});
        let missing = json!({"status": "missing"});
        let (mark, funding) = if !venue.listing.context {
            (unsupported.clone(), unsupported.clone())
        } else if let Some((_, record)) = self.latest("context", self.now)? {
            let Event::Context { mark, funding } = &record.event else {
                return Err("expected a recorded context".into());
            };
            let (time, basis) = record.source();
            let status = self.status(time)?;
            let stat = |value: Dec, unit: &str| {
                json!({"status": status, "value": text(value), "unit": unit,
                    "source_time_ms": time, "time_basis": basis})
            };
            let funding = funding
                .as_deref()
                .map(|raw| bounded_decimal(raw, 18, 18).ok_or("invalid funding rate"))
                .transpose()?;
            (
                stat(recording_price(mark)?, venue.listing.quote),
                // Hyperliquid funding is an hourly rate.
                funding.map_or_else(|| missing.clone(), |rate| stat(rate, "fraction_per_hour")),
            )
        } else {
            (missing.clone(), missing.clone())
        };
        Ok(json!({
            "mark": mark, "oracle": unsupported, "funding": funding,
            "open_interest": unsupported, "funding_countdown": unsupported,
            "volume_24h": self.volume(&venue.listing.base)?,
        }))
    }

    /// Base volume over the last 24 hours, only when the stream covered all of it.
    fn volume(&self, base: &str) -> Result<Value> {
        let start = self.now - RETENTION;
        if !self
            .coverage()?
            .is_some_and(|coverage| coverage.complete(start, coverage.last))
        {
            return Ok(json!({"status": "missing"}));
        }
        let mut total = Dec::parse("0")?;
        let mut newest = None;
        for print in self.prints(start, i64::MAX)? {
            if print.time >= start {
                total = total.checked_add(&print.level.size)?;
                newest = Some((print.time, print.basis));
            }
        }
        let Some((time, basis)) = newest else {
            return Ok(json!({"status": "missing"}));
        };
        Ok(
            json!({"status": self.status(time)?, "value": text(total), "unit": base,
            "source_time_ms": time, "time_basis": basis}),
        )
    }
}

#[cfg(test)]
mod tests;
