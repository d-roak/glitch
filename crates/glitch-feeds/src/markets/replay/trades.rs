use num_bigint::BigUint;

use super::{BASIS, Dec, Result, Value, amm, freshness, json, text};
use crate::markets::ROUND;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Log {
    log_index: u64,
    data: String,
}

#[derive(Serialize)]
struct Trade {
    id: String,
    source_time_ms: i64,
    side: &'static str,
    price: String,
    size: String,
}

pub(super) struct BlockTrades {
    rows: Vec<Trade>,
    omitted: usize,
}

impl BlockTrades {
    pub(super) fn complete_prices(&self) -> Option<impl Iterator<Item = (&str, &str, i64)>> {
        (self.omitted == 0).then(|| {
            self.rows
                .iter()
                .map(|row| (row.price.as_str(), row.size.as_str(), row.source_time_ms))
        })
    }

    pub(super) fn decode(mut logs: Vec<Log>, block_hash: &str, time: i64) -> Result<Self> {
        if logs.len() > 256 {
            return Err("too many swap logs in a block".into());
        }
        logs.sort_unstable_by_key(|log| log.log_index);
        if logs
            .windows(2)
            .any(|pair| matches!(pair, [left, right] if left.log_index == right.log_index))
        {
            return Err("duplicate swap log index".into());
        }
        let mut rows = Vec::new();
        let mut omitted = 0;
        for log in logs {
            let [counter_in, base_in, counter_out, base_out]: [BigUint; 4] =
                amm::state::words(&log.data, 4)?
                    .try_into()
                    .map_err(|_| "invalid swap data")?;
            if [&counter_in, &base_in, &counter_out, &base_out]
                .iter()
                .any(|amount| amount.bits() > 112)
            {
                return Err("swap amount exceeds pool reserve width".into());
            }
            let legs =
                [&counter_in, &base_in, &counter_out, &base_out].map(|amount| amount.bits() > 0);
            let (side, base, counter) = match legs {
                [true, false, false, true] => ("buy", base_out, counter_in),
                [false, true, true, false] => ("sell", base_in, counter_out),
                _ if (legs[0] || legs[1]) && (legs[2] || legs[3]) => {
                    omitted += 1;
                    continue;
                }
                _ => return Err("swap must have an input and output".into()),
            };
            let size = amm::decimal_units(&base, 18)?;
            let counter = amm::decimal_units(&counter, 6)?;
            let price = counter.div_round(&size, -8, ROUND)?;
            if !price.compare(&Dec::parse("0")?).is_gt() {
                omitted += 1;
                continue;
            }
            rows.push(Trade {
                id: format!("{block_hash}:{}", log.log_index),
                source_time_ms: time,
                side,
                price: text(price),
                size: text(size),
            });
        }
        Ok(Self { rows, omitted })
    }
}

pub(super) fn response(history: &[super::Observation], now: i64) -> Value {
    let Some(last) = history.iter().rev().find(|row| row.trades.is_some()) else {
        return super::unsupported();
    };
    let mut rows = Vec::new();
    let mut omitted = 0;
    for block in history.iter().filter_map(|row| row.trades.as_ref()) {
        omitted += block.omitted;
        rows.extend(block.rows.iter());
    }
    let source = rows
        .last()
        .map(|row| row.source_time_ms)
        .unwrap_or(last.time);
    let skipped = rows.len().saturating_sub(50);
    let rows: Vec<_> = rows.into_iter().skip(skipped).collect();
    json!({
        "captured": true, "coverage": "sampled_blocks", "time_basis": BASIS,
        "status": freshness(source, now), "source_time_ms": source,
        "latest_sampled_block_time_ms": last.time,
        "omitted_swaps": omitted, "truncated": skipped > 0,
        "trades": rows,
    })
}
