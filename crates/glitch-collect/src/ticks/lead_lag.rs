//! Exact asynchronous BBO inputs for an exploratory Hyperliquid lead–lag study.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{
    ArchiveError, VerifiedArchive,
    archive::{Event, scan_archive},
    order_flow::decode_book,
};

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
pub enum Follower {
    #[serde(rename = "ETH")]
    Eth,
    #[serde(rename = "SOL")]
    Sol,
}

impl Follower {
    const fn coin(self) -> &'static str {
        match self {
            Self::Eth => "ETH",
            Self::Sol => "SOL",
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PairRequest {
    pub follower: Follower,
    pub start_ms: u64,
    pub end_ms: u64,
    pub max_quote_gap_ms: u64,
    pub max_source_age_ms: u64,
    pub max_clock_divergence_ms: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Quote {
    pub receipt_ms: u64,
    pub source_ms: u64,
    /// Exact decimal midpoint, encoded as a string.
    pub midpoint: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PairedQuotes {
    pub btc: Vec<Quote>,
    pub follower: Vec<Quote>,
    /// Maximum receipt minus exchange timestamp among accepted quotes.
    pub max_receipt_age_ms: u64,
    /// Maximum elapsed wall/monotonic difference since the connection anchor.
    pub max_clock_divergence_ms: u64,
}

#[derive(Debug)]
pub struct PairReplay {
    pub archive: VerifiedArchive,
    pub request: PairRequest,
    /// Unavailable if either stream lacks coverage or continuity.
    pub quotes: Option<PairedQuotes>,
}

struct Connection {
    id: u64,
    wall_ms: u64,
    monotonic_ns: u64,
    last_receipt_ms: u64,
}

impl Connection {
    fn new(event: &Event<'_>) -> Self {
        Self {
            id: event.connection,
            wall_ms: event.received_ms,
            monotonic_ns: event.monotonic_ns,
            last_receipt_ms: event.received_ms,
        }
    }

    fn observe(&mut self, event: &Event<'_>) -> Option<u64> {
        if self.id != event.connection || event.received_ms < self.last_receipt_ms {
            return None;
        }
        self.last_receipt_ms = event.received_ms;
        Some(
            (event.received_ms - self.wall_ms)
                .abs_diff((event.monotonic_ns - self.monotonic_ns) / 1_000_000),
        )
    }
}

fn spans_window(quotes: &[Quote], request: PairRequest) -> bool {
    quotes
        .first()
        .zip(quotes.last())
        .is_some_and(|(first, last)| {
            first.receipt_ms < last.receipt_ms
                && first.source_ms < last.source_ms
                && first.receipt_ms - request.start_ms <= request.max_quote_gap_ms
                && request.end_ms - last.receipt_ms <= request.max_quote_gap_ms
                && request.end_ms - last.source_ms <= request.max_source_age_ms
        })
}

/// Read BTC and ETH or SOL in the inclusive receipt-time window. Ties are
/// preserved in archive order. Both streams must cover a single connection.
///
/// # Errors
/// Returns an error for an invalid window or an invalid/unmatched archive.
pub fn read_pair(capture: &Path, request: PairRequest) -> Result<PairReplay, ArchiveError> {
    if request.start_ms >= request.end_ms
        || request.max_quote_gap_ms == 0
        || request.max_source_age_ms == 0
    {
        return Err(ArchiveError::Invalid("invalid paired BBO window or limits"));
    }
    let follower = request.follower.coin();
    let mut connection = None::<Connection>;
    let mut started = false;
    let mut past_end = false;
    let mut broken = false;
    let mut quotes = PairedQuotes {
        btc: Vec::new(),
        follower: Vec::new(),
        max_receipt_age_ms: 0,
        max_clock_divergence_ms: 0,
    };
    let archive = scan_archive(
        capture,
        Some((&["BTC", follower], request.end_ms)),
        &mut |event| {
            if event.received_ms > request.end_ms {
                past_end = true;
                return Ok(());
            }
            if past_end || (started && event.received_ms < request.start_ms) {
                broken = true;
            }
            if broken {
                return Ok(());
            }
            if !started && event.received_ms <= request.start_ms && event.kind == "connected" {
                connection = Some(Connection::new(&event));
                return Ok(());
            }
            if event.received_ms < request.start_ms {
                if event.kind != "message" {
                    connection = None;
                } else if let Some(active) = &mut connection
                    && active
                        .observe(&event)
                        .is_none_or(|delta| delta > request.max_clock_divergence_ms)
                {
                    connection = None;
                }
                return Ok(());
            }
            started = true;
            let Some(divergence) = connection
                .as_mut()
                .and_then(|active| active.observe(&event))
            else {
                broken = true;
                return Ok(());
            };
            if event.kind != "message" || divergence > request.max_clock_divergence_ms {
                broken = true;
                return Ok(());
            }
            quotes.max_clock_divergence_ms = quotes.max_clock_divergence_ms.max(divergence);
            let Some(message) = event.message.filter(|message| message.channel == "bbo") else {
                return Ok(());
            };
            let series = match message.coin.as_deref() {
                Some("BTC") => &mut quotes.btc,
                Some(coin) if coin == follower => &mut quotes.follower,
                _ => return Ok(()),
            };
            let source_ms = message
                .source_ms
                .ok_or(ArchiveError::Invalid("validated BBO time missing"))?;
            let Some(age) = event.received_ms.checked_sub(source_ms) else {
                broken = true;
                return Ok(());
            };
            let data = message
                .payload
                .get("data")
                .ok_or(ArchiveError::Invalid("validated BBO data missing"))?;
            let Some(book) = decode_book::<1>(data)? else {
                broken = true;
                return Ok(());
            };
            if age > request.max_source_age_ms
                || series.last().is_some_and(|last| {
                    source_ms < last.source_ms
                        || event.received_ms - last.receipt_ms > request.max_quote_gap_ms
                })
            {
                broken = true;
                return Ok(());
            }
            let [bid] = book.bids;
            let [ask] = book.asks;
            series.push(Quote {
                receipt_ms: event.received_ms,
                source_ms,
                midpoint: (bid.price + ask.price).half().to_string(),
            });
            quotes.max_receipt_age_ms = quotes.max_receipt_age_ms.max(age);
            Ok(())
        },
    )?;
    let available =
        !broken && spans_window(&quotes.btc, request) && spans_window(&quotes.follower, request);
    Ok(PairReplay {
        archive,
        request,
        quotes: available.then_some(quotes),
    })
}
