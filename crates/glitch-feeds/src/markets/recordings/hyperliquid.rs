//! Offline conversion of public Hyperliquid snapshot, trade and context frames.

use serde::Deserialize;

use super::{Book, Event, MAX_BATCH, Record, Side, Sources, WireLevel, append, recording_level};
use crate::Result;
use std::{io::Read, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReceivedFrame {
    received_ms: i64,
    frame: Frame,
}

#[derive(Deserialize)]
#[serde(tag = "channel", content = "data")]
enum Frame {
    #[serde(rename = "l2Book")]
    Book {
        coin: String,
        time: i64,
        levels: [Vec<Level>; 2],
    },
    #[serde(rename = "trades")]
    Trades(Vec<Trade>),
    #[serde(rename = "activeAssetCtx")]
    Context { coin: String, ctx: Context },
    #[serde(rename = "subscriptionResponse")]
    Subscription(serde::de::IgnoredAny),
    #[serde(rename = "pong")]
    Pong,
}

#[derive(Deserialize)]
struct Level {
    px: String,
    sz: String,
    // Required in the wire format, but the replay archive stores aggregated size.
    #[serde(rename = "n")]
    _count: u32,
}

#[derive(Deserialize)]
struct Trade {
    coin: String,
    time: i64,
    tid: i64,
    side: Aggressor,
    px: String,
    sz: String,
}

#[derive(Deserialize)]
enum Aggressor {
    B,
    A,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Context {
    mark_px: String,
    funding: String,
}

impl Frame {
    fn records(self, instrument: &str, received_ms: i64, depth: usize) -> Result<Vec<Record>> {
        let record = |venue_ms, event| Record {
            received_ms,
            venue_ms,
            event,
        };
        let check_coin = |coin: &str| -> Result<()> {
            if coin != instrument {
                return Err("frame instrument does not match the recording stream".into());
            }
            Ok(())
        };
        match self {
            Self::Subscription(_) | Self::Pong => Ok(Vec::new()),
            Self::Book {
                coin,
                time,
                levels: [bids, asks],
            } => {
                check_coin(&coin)?;
                // Validate full snapshots before dropping deeper levels.
                let parse = |rows: &[Level]| -> Result<Vec<_>> {
                    rows.iter()
                        .map(|level| recording_level(&level.px, &level.sz))
                        .collect()
                };
                Book::new(time, "venue", parse(&bids)?, parse(&asks)?)?;
                let top = |rows: Vec<Level>| {
                    rows.into_iter()
                        .take(depth)
                        .map(|row| WireLevel {
                            price: row.px,
                            size: row.sz,
                        })
                        .collect()
                };
                Ok(vec![record(
                    Some(time),
                    Event::Book {
                        bids: top(bids),
                        asks: top(asks),
                    },
                )])
            }
            Self::Trades(mut trades) => {
                // A frame has one receipt time. Preserve wire order for ties.
                trades.sort_by_key(|trade| trade.time);
                trades
                    .into_iter()
                    .map(|trade| {
                        check_coin(&trade.coin)?;
                        let side = match trade.side {
                            Aggressor::B => Side::Buy,
                            Aggressor::A => Side::Sell,
                        };
                        Ok(record(
                            Some(trade.time),
                            Event::Trade {
                                id: trade.tid,
                                side: Some(side),
                                price: trade.px,
                                size: trade.sz,
                            },
                        ))
                    })
                    .collect()
            }
            Self::Context { coin, ctx } => {
                check_coin(&coin)?;
                Ok(vec![record(
                    None,
                    Event::Context {
                        mark: ctx.mark_px,
                        funding: Some(ctx.funding),
                    },
                )])
            }
        }
    }
}

/// Decodes one live frame. Every l2Book frame is a full snapshot.
pub(super) fn decode(
    raw: &str,
    instrument: &str,
    received_ms: i64,
    depth: usize,
) -> Result<Vec<Record>> {
    serde_json::from_str::<Frame>(raw)?.records(instrument, received_ms, depth)
}

pub(crate) fn import_frames(
    root: &Path,
    sources: &Sources,
    instrument: &str,
    now: impl FnOnce() -> Result<i64>,
    input: impl Read,
) -> Result<usize> {
    let venue = "hyperliquid";
    if !sources.supports(venue, instrument) {
        return Err("unknown Hyperliquid recording stream".into());
    }
    let mut batch = Vec::new();
    input.take(MAX_BATCH + 1).read_to_end(&mut batch)?;
    if batch.is_empty() || batch.len() as u64 > MAX_BATCH {
        return Err("invalid wire batch size".into());
    }
    let now = now()?;
    let mut normalized = Vec::new();
    let mut last_receipt = sources.cutoff(now).max(0);
    for line in batch
        .strip_suffix(b"\n")
        .unwrap_or(&batch)
        .split(|byte| *byte == b'\n')
    {
        let received: ReceivedFrame = serde_json::from_slice(line)?;
        if received.received_ms < last_receipt || received.received_ms > now {
            return Err("invalid frame receipt time".into());
        }
        last_receipt = received.received_ms;
        let records =
            received
                .frame
                .records(instrument, received.received_ms, sources.recording.depth)?;
        for record in records {
            serde_json::to_writer(&mut normalized, &record)?;
            normalized.push(b'\n');
            if normalized.len() as u64 > MAX_BATCH {
                return Err("normalized wire batch exceeds byte limit".into());
            }
        }
    }
    if normalized.is_empty() {
        return Ok(0);
    }
    append(root, sources, venue, instrument, now, normalized.as_slice())
}

#[cfg(test)]
mod tests;
