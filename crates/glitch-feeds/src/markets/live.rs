use std::{
    collections::BTreeMap,
    sync::{Arc, RwLock},
    thread,
    time::{Duration, Instant},
};

use glitch_collect::{Error, RequestBudget, coinbase::CoinbaseClient};
use serde::Deserialize;

use super::{
    coinbase_stats::{Stats, StatsHistory},
    *,
};

mod candles;
mod trades;
use candles::{CandlePage, poll_window};
use trades::{TradeHistory, TradePage};

const POLL_INTERVAL: Duration = Duration::from_secs(60);
const MAX_LEVELS: usize = 100;
const PAIR: &str = "BTC-USD";
const ID: &str = "coinbase";

#[derive(Deserialize)]
struct ProductBook {
    sequence: u64,
    time: String,
    #[serde(default)]
    auction_mode: bool,
    bids: Vec<(String, String, u64)>,
    asks: Vec<(String, String, u64)>,
}

struct Observation {
    received_ms: i64,
    sequence: u64,
    book: Book,
}

impl Observation {
    fn parse(bytes: &[u8], received_ms: i64) -> Result<Self> {
        let wire: ProductBook = serde_json::from_slice(bytes)?;
        let source = source_time(&wire.time)?;
        if wire.auction_mode || source > received_ms {
            return Err("indicative or future Coinbase book".into());
        }
        let book = Book::new(
            source,
            "venue",
            levels(wire.bids, Ordering::Greater)?,
            levels(wire.asks, Ordering::Less)?,
        )?;
        Ok(Self {
            received_ms,
            sequence: wire.sequence,
            book,
        })
    }
}

pub(super) fn source_time(raw: &str) -> Result<i64> {
    let (day, clock) = raw
        .strip_suffix('Z')
        .or_else(|| raw.strip_suffix("+00:00"))
        .and_then(|value| value.split_once('T'))
        .ok_or("expected a UTC Coinbase timestamp")?;
    let (clock, fraction) = clock.split_once('.').unwrap_or((clock, "0"));
    let mut fields = clock.split(':');
    let mut part = |upper| -> Result<i64> {
        let field = fields.next().ok_or("missing Coinbase clock field")?;
        if field.len() != 2 || !field.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err("invalid Coinbase clock field".into());
        }
        let value = field.parse()?;
        if value > upper {
            return Err("Coinbase clock field out of range".into());
        }
        Ok(value)
    };
    let (hour, minute, second) = (part(23)?, part(59)?, part(59)?);
    if fields.next().is_some()
        || !(1..=9).contains(&fraction.len())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err("invalid Coinbase fractional timestamp".into());
    }
    let millis = fraction
        .bytes()
        .chain(std::iter::repeat(b'0'))
        .take(3)
        .fold(0_i64, |value, byte| value * 10 + i64::from(byte - b'0'));
    Ok((crate::coverage::date(day)? + hour * 60 + minute) * MINUTE + second * 1000 + millis)
}

fn levels(rows: Vec<(String, String, u64)>, order: Ordering) -> Result<Vec<Level>> {
    let mut levels = rows
        .into_iter()
        .map(|(price, size, count)| {
            if count == 0 {
                return Err("empty aggregated Coinbase price level".into());
            }
            Level::parse(&price, &size)
        })
        .collect::<Result<Vec<_>>>()?;
    levels.sort_unstable_by(|a, b| {
        if order == Ordering::Less {
            a.price.compare(&b.price)
        } else {
            b.price.compare(&a.price)
        }
    });
    if levels
        .windows(2)
        .any(|pair| matches!(pair, [a, b] if a.price.compare(&b.price) == Ordering::Equal))
    {
        return Err("repeated aggregated Coinbase price level".into());
    }
    levels.truncate(MAX_LEVELS);
    Ok(levels)
}

#[derive(Default)]
struct History(BTreeMap<i64, Arc<Observation>>);

impl History {
    fn latest(&self, now: i64) -> Option<Arc<Observation>> {
        let minute = now / MINUTE * MINUTE;
        self.0
            .range((minute - RETENTION + MINUTE)..=minute)
            .rev()
            .find(|(_, observation)| observation.received_ms <= now)
            .map(|(_, observation)| Arc::clone(observation))
    }

    fn record(&mut self, observation: Observation) -> Result<()> {
        if self.0.last_key_value().is_some_and(|(_, last)| {
            observation.received_ms < last.received_ms
                || observation.sequence < last.sequence
                || observation.book.source_time_ms < last.book.source_time_ms
        }) {
            return Err("Coinbase book snapshot regressed".into());
        }
        let minute = observation.received_ms / MINUTE * MINUTE;
        self.0.retain(|sample, _| *sample > minute - RETENTION);
        drop(self.0.insert(minute, Arc::new(observation)));
        Ok(())
    }
}

pub(crate) struct LiveMarkets {
    fee: Dec,
    history: Arc<RwLock<History>>,
    candles: Arc<RwLock<Option<Arc<CandlePage>>>>,
    trades: Arc<RwLock<TradeHistory>>,
    stats: Arc<RwLock<StatsHistory>>,
}

impl LiveMarkets {
    fn new(fee: Dec) -> Self {
        Self {
            fee,
            history: Arc::default(),
            candles: Arc::default(),
            trades: Arc::default(),
            stats: Arc::default(),
        }
    }

    pub(super) fn start(fee: Dec) -> Result<Self> {
        let markets = Self::new(fee);
        let history = Arc::clone(&markets.history);
        let candles = Arc::clone(&markets.candles);
        let trades = Arc::clone(&markets.trades);
        let stats = Arc::clone(&markets.stats);
        let mut client = CoinbaseClient::new()?;
        drop(
            thread::Builder::new()
                .name("market-coinbase".into())
                .spawn(move || {
                    let mut candle_end = 0;
                    loop {
                        let started = Instant::now();
                        // One book request per cycle, paced against shared Coinbase state.
                        match RequestBudget::new(1)
                            .and_then(|mut budget| client.btc_usd_book(&mut budget.scope()))
                        {
                            Ok(response) => {
                                let result = (|| {
                                    let snapshot = Observation::parse(
                                        &response.bytes,
                                        i64::try_from(response.received_ms)?,
                                    )?;
                                    history
                                        .write()
                                        .map_err(|_| "market history lock poisoned")?
                                        .record(snapshot)
                                })();
                                if let Err(error) = result {
                                    eprintln!("Coinbase market snapshot rejected: {error}");
                                }
                            }
                            Err(
                                error @ (Error::RateLimited
                                | Error::GeoBlocked
                                | Error::HttpStatus(401 | 403)),
                            ) => {
                                eprintln!("Coinbase market polling stopped: {error}");
                                break;
                            }
                            Err(error) => {
                                eprintln!("Coinbase market snapshot unavailable: {error}")
                            }
                        }
                        let window = match crate::http::now_ms() {
                            Ok(now) => poll_window(now),
                            Err(error) => {
                                eprintln!("Coinbase market candle clock unavailable: {error}");
                                None
                            }
                        };
                        if let Some(window) = window
                            && window.end > candle_end
                        {
                            candle_end = window.end;
                            match RequestBudget::new(1).and_then(|mut budget| {
                                client.btc_usd_market_candles(window, &mut budget.scope())
                            }) {
                                Ok(response) => {
                                    let result =
                                        CandlePage::parse(window, response).and_then(|page| {
                                            let mut cache = candles
                                                .write()
                                                .map_err(|_| "market candle lock poisoned")?;
                                            *cache = Some(Arc::new(page));
                                            Ok(())
                                        });
                                    if let Err(error) = result {
                                        eprintln!("Coinbase market candle page rejected: {error}");
                                    }
                                }
                                Err(
                                    error @ (Error::RateLimited
                                    | Error::GeoBlocked
                                    | Error::HttpStatus(401 | 403)),
                                ) => {
                                    eprintln!("Coinbase market polling stopped: {error}");
                                    break;
                                }
                                Err(error) => {
                                    eprintln!("Coinbase market candles unavailable: {error}");
                                }
                            }
                        }
                        match RequestBudget::new(1).and_then(|mut budget| {
                            client.btc_usd_market_trades(&mut budget.scope())
                        }) {
                            Ok(response) => {
                                let result = TradePage::parse(response).and_then(|page| {
                                    let mut cache = trades
                                        .write()
                                        .map_err(|_| "market trades lock poisoned")?;
                                    cache.record(page)
                                });
                                if let Err(error) = result {
                                    eprintln!("Coinbase market trade page rejected: {error}");
                                }
                            }
                            Err(
                                error @ (Error::RateLimited
                                | Error::GeoBlocked
                                | Error::HttpStatus(401 | 403)),
                            ) => {
                                eprintln!("Coinbase market polling stopped: {error}");
                                break;
                            }
                            Err(error) => {
                                eprintln!("Coinbase market trades unavailable: {error}");
                            }
                        }
                        match RequestBudget::new(1)
                            .and_then(|mut budget| client.btc_usd_market_stats(&mut budget.scope()))
                        {
                            Ok(response) => {
                                let result = (|| {
                                    let snapshot = Stats::parse(
                                        &response.bytes,
                                        i64::try_from(response.received_ms)?,
                                    )?;
                                    let mut cache =
                                        stats.write().map_err(|_| "market stats lock poisoned")?;
                                    snapshot.record(&mut cache)
                                })();
                                if let Err(error) = result {
                                    eprintln!("Coinbase market stats rejected: {error}");
                                }
                            }
                            Err(
                                error @ (Error::RateLimited
                                | Error::GeoBlocked
                                | Error::HttpStatus(401 | 403)),
                            ) => {
                                eprintln!("Coinbase market polling stopped: {error}");
                                break;
                            }
                            Err(error) => {
                                eprintln!("Coinbase market stats unavailable: {error}");
                            }
                        }
                        thread::sleep(POLL_INTERVAL.saturating_sub(started.elapsed()));
                    }
                })?,
        );
        Ok(markets)
    }

    pub(super) fn route(&self, path: &str, query: &str, now: i64) -> Result<Response> {
        let minute = now / MINUTE * MINUTE;
        let window = if path == "/api/markets/BTC-USD/quotes" {
            let Some((size, window)) = quote_query(query) else {
                return Ok(error(
                    400,
                    "expected positive base size and window=5m,15m,1h,4h,24h",
                ));
            };
            Some((size, window))
        } else {
            None
        };
        let mut value = match path {
            "/api/markets" if query.is_empty() => json!({
                "markets": [{"pair": PAIR, "base": "BTC", "quote": "USD", "class": "crypto",
                    "venues": [Venue::Coinbase.metadata()]}],
                "retention_ms": RETENTION, "quote_sample_ms": MINUTE,
                "comparison": "Coinbase BTC-USD spot only; up to 100 displayed levels per side",
            }),
            "/api/markets" => return Ok(error(400, "markets does not accept query parameters")),
            "/api/markets/BTC-USD/venues/coinbase/book" if query.is_empty() => {
                match self.latest(now)? {
                    Some(observation) => {
                        let mut view = observation.book.view(now)?;
                        let fields = view.as_object_mut().ok_or("expected book object")?;
                        drop(fields.insert("sequence".into(), json!(observation.sequence)));
                        drop(
                            fields.insert("received_at_ms".into(), json!(observation.received_ms)),
                        );
                        view
                    }
                    None => json!({"status": "missing"}),
                }
            }
            "/api/markets/BTC-USD/venues/coinbase/stats" => {
                let snapshot = self
                    .stats
                    .read()
                    .map_err(|_| "market stats lock poisoned")?;
                if query.is_empty() {
                    snapshot.latest(now)
                } else {
                    let Some(window) = query.strip_prefix("window=").and_then(history_window)
                    else {
                        return Ok(error(400, "expected window=5m,15m,1h,4h,24h"));
                    };
                    snapshot.sampled(now, window)
                }
            }
            "/api/markets/BTC-USD/venues/coinbase/trades" => {
                let cache = self
                    .trades
                    .read()
                    .map_err(|_| "market trades lock poisoned")?;
                if query.is_empty() {
                    cache.latest(now)
                } else {
                    let Some(window) = query.strip_prefix("window=").and_then(history_window)
                    else {
                        return Ok(error(400, "expected window=5m,15m,1h,4h,24h"));
                    };
                    let snapshot = cache.clone();
                    drop(cache);
                    snapshot.sampled(now, window)
                }
            }
            "/api/markets/BTC-USD/venues/coinbase/candles" => {
                let Some(interval) = query.strip_prefix("interval=").and_then(candle_interval)
                else {
                    return Ok(error(400, "expected interval=5m,15m,1h,4h"));
                };
                let page = self
                    .candles
                    .read()
                    .map_err(|_| "market candle lock poisoned")?
                    .clone();
                CandlePage::view(page.as_deref(), interval, now)?
            }
            "/api/markets/BTC-USD/depth" if query.is_empty() => {
                self.depth(self.latest(now)?.as_deref().map(|obs| &obs.book), now)?
            }
            "/api/markets/BTC-USD/quotes" => {
                let (size, window) = window.ok_or("missing quote query")?;
                self.quotes(now, minute, size, window)?
            }
            "/api/markets/BTC-USD/depth" | "/api/markets/BTC-USD/venues/coinbase/book" => {
                return Ok(error(400, "resource does not accept query parameters"));
            }
            _ => return Ok(error(404, "unknown market route")),
        };
        let fields = value
            .as_object_mut()
            .ok_or("expected market response object")?;
        drop(fields.insert("mock".into(), json!(false)));
        Ok((200, value))
    }

    fn latest(&self, now: i64) -> Result<Option<Arc<Observation>>> {
        Ok(self
            .history
            .read()
            .map_err(|_| "market history lock poisoned")?
            .latest(now))
    }

    fn fee(&self) -> Value {
        json!({"kind": "assumed_quote_currency_taker_fee", "bps": text(self.fee),
            "label": "Operator-configured Coinbase assumption"})
    }

    fn depth(&self, book: Option<&Book>, now: i64) -> Result<Value> {
        let Some(book) = book else {
            return Ok(json!({"pair": PAIR, "status": "missing",
                "reference_mid": {"venue": ID, "status": "missing"},
                "venues": [{"venue": ID, "status": "missing", "fee": self.fee(),
                    "bids": [], "asks": []}]}));
        };
        let mid = book.mid()?;
        Ok(
            json!({"pair": PAIR, "reference_mid": reference_view(book, mid, now),
            "venues": [{"venue": ID, "status": freshness(book.source_time_ms, now),
                "source_time_ms": book.source_time_ms, "time_basis": book.time_basis,
                "fee": self.fee(), "bids": depth_levels(&book.bids, mid)?,
                "asks": depth_levels(&book.asks, mid)?}]}),
        )
    }

    fn quotes(&self, now: i64, minute: i64, size: Dec, window: i64) -> Result<Value> {
        let history = self
            .history
            .read()
            .map_err(|_| "market history lock poisoned")?;
        let latest = history.latest(now);
        let reference = latest.as_deref().map(|observation| &observation.book);
        let observations = sample_times(minute, window)
            .map(|sample| {
                (
                    sample,
                    history
                        .0
                        .get(&sample)
                        .filter(|obs| obs.received_ms <= now)
                        .cloned(),
                )
            })
            .collect::<Vec<_>>();
        drop(history);
        let buy = fee_multiplier(self.fee, true)?;
        let sell = fee_multiplier(self.fee, false)?;
        let mid = reference.map(Book::mid).transpose()?;
        let mut points = Vec::with_capacity(observations.len());
        let mut ranking = Vec::new();
        for (sample, observation) in observations {
            let Some(observation) = observation else {
                points.push(json!({"sample_time_ms": sample,
                    "bid": {"status": "missing"}, "ask": {"status": "missing"}}));
                continue;
            };
            let book = &observation.book;
            let as_of = if sample == minute {
                now
            } else {
                observation.received_ms
            };
            let status = freshness(book.source_time_ms, as_of);
            let (bid, ask) = if status == "ok" {
                (
                    quote(&book.bids, size, sell)?,
                    quote(&book.asks, size, buy)?,
                )
            } else {
                (Quote::Unavailable(status), Quote::Unavailable(status))
            };
            if sample == minute
                && let (Some(mid), Quote::Priced { net: bid, .. }, Quote::Priced { net: ask, .. }) =
                    (mid, &bid, &ask)
            {
                ranking.push(ranking_row(ID, book.source_time_ms, *bid, *ask, mid)?.1);
            }
            points.push(json!({"sample_time_ms": observation.received_ms,
                "source_time_ms": book.source_time_ms, "time_basis": book.time_basis,
                "bid": bid.view(), "ask": ask.view()}));
        }
        let (status, reference) = reference.zip(mid).map_or_else(
            || ("missing", json!({"venue": ID, "status": "missing"})),
            |(book, mid)| ("ok", reference_view(book, mid, now)),
        );
        Ok(
            json!({"pair": PAIR, "size": text(size), "window_ms": window,
            "status": status, "reference_mid": reference,
            "venues": [{"venue": ID, "fee": self.fee(), "points": points}], "ranking": ranking}),
        )
    }
}

#[cfg(test)]
mod tests;
