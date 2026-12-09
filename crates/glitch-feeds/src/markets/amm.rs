use serde::Deserialize;

use super::{
    Dec, MINUTE, Quote, ROUND, Result, Value, decimal, evm_quotes, fee_multiplier, freshness, json,
    offset_bps, pamm, positive, ranking_row, sample_times, text,
};

pub(super) const ID: &str = "mock-amm";
pub(super) const SIZES: [&str; 5] = ["0.01", "0.1", "1", "10", "100"];
const TIME_BASIS: &str = "synthetic_snapshot";

pub(super) fn metadata() -> Value {
    json!({
        "id": ID, "kind": "amm", "symbol": evm_quotes::MOCK_PAIR,
        "instrument": "spot", "native_quote_currency": "USDC",
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReserveSnapshot {
    base_reserve: String,
    quote_reserve: String,
    fee_bps: String,
    source_time_ms: i64,
}

pub(super) struct Pool {
    pub(super) base: Dec,
    pub(super) counter: Dec,
    fee_bps: Dec,
    input_multiplier: Dec,
    source: i64,
}

impl Pool {
    pub(super) fn parse(payload: &str) -> Result<Self> {
        let wire: ReserveSnapshot = serde_json::from_str(payload)?;
        let base = positive(&wire.base_reserve).ok_or("invalid base reserve")?;
        let counter = positive(&wire.quote_reserve).ok_or("invalid quote reserve")?;
        let max_fee = Dec::parse("1000")?;
        let fee_bps = decimal(&wire.fee_bps)
            .filter(|value| !wire.fee_bps.starts_with('-') && value.compare(&max_fee).is_le())
            .ok_or("invalid pool fee")?;
        if wire.source_time_ms < 0 {
            return Err("invalid snapshot time".into());
        }
        Self::new(base, counter, fee_bps, wire.source_time_ms)
    }

    pub(super) fn new(base: Dec, counter: Dec, fee_bps: Dec, source: i64) -> Result<Self> {
        Ok(Self {
            base,
            counter,
            fee_bps,
            input_multiplier: fee_multiplier(fee_bps, false)?,
            source,
        })
    }

    fn mock(time: i64) -> Result<Self> {
        let counter = 2_500_000 + (time / MINUTE).rem_euclid(61) * 100;
        Self::parse(&format!(
            r#"{{"base_reserve":"1000","quote_reserve":"{counter}","fee_bps":"30","source_time_ms":{time}}}"#
        ))
    }

    fn fee(&self) -> Value {
        json!({"kind": "assumed_pool_input_fee", "bps": text(self.fee_bps),
            "label": format!("MOCK pool input fee · {} bps · excludes gas", text(self.fee_bps))})
    }

    fn reference(&self, now: i64, mid: Dec) -> Value {
        json!({
            "venue": ID, "price": text(mid), "source_time_ms": self.source,
            "time_basis": TIME_BASIS, "status": freshness(self.source, now),
        })
    }

    pub(super) fn mid(&self) -> Result<Dec> {
        Ok(self.counter.div_round(&self.base, -8, ROUND)?)
    }

    pub(super) fn quote(&self, size: Dec) -> Result<(Quote, Quote)> {
        // With x*y=k, divide each swap's quote amount by the exact base size.
        // On sells the fee reduces base input; on buys it increases quote input.
        let effective_base = size.mul_round(&self.input_multiplier, -20, ROUND)?;
        let bid = Quote::Priced {
            net: self
                .counter
                .mul_round(&self.input_multiplier, -20, ROUND)?
                .div_round(&self.base.checked_add(&effective_base)?, -8, ROUND)?,
            gross: self
                .counter
                .div_round(&self.base.checked_add(&size)?, -8, ROUND)?,
        };
        let ask = if size.compare(&self.base).is_lt() {
            let remaining = self.base.checked_sub(&size)?;
            Quote::Priced {
                net: self.counter.div_round(
                    &remaining.mul_round(&self.input_multiplier, -24, ROUND)?,
                    -8,
                    ROUND,
                )?,
                gross: self.counter.div_round(&remaining, -8, ROUND)?,
            }
        } else {
            // Reserve exhaustion requires infinite input. Round the available
            // size down to a supported increment strictly below the reserve.
            let step = Dec::parse("0.00000001")?;
            let rounded = self.base.quantize(-8, glitch_num::RoundingMode::Floor)?;
            let available = if rounded.compare(&self.base).is_eq() {
                rounded.checked_sub(&step)?
            } else {
                rounded
            };
            Quote::Insufficient(available)
        };
        Ok((bid, ask))
    }

    pub(super) fn depth_side(&self, mid: Dec, buy: bool) -> Result<Vec<Value>> {
        let invariant = self.base.mul_round(&self.counter, -36, ROUND)?;
        SIZES
            .into_iter()
            .flat_map(|size| match Dec::parse(size) {
                Ok(size) if buy && size.compare(&self.base).is_ge() => None,
                result => Some(result),
            })
            .map(|size| {
                let size = size?;
                let remaining = if buy {
                    self.base.checked_sub(&size)?
                } else {
                    self.base.checked_add(&size)?
                };
                // The pre-fee marginal price is k divided by the squared base
                // reserve after moving this cumulative amount along the curve.
                let price = invariant.div_round(
                    &remaining.mul_round(&remaining, -36, ROUND)?,
                    -8,
                    ROUND,
                )?;
                Ok(json!({
                    "offset_bps": text(offset_bps(price.checked_sub(&mid)?, mid)?),
                    "price": text(price), "cumulative_size": text(size),
                }))
            })
            .collect()
    }
}

pub(super) fn ladder(now: i64, latest: i64) -> Result<Value> {
    let pool = Pool::mock(latest)?;
    let quotes = SIZES.into_iter().map(|size| {
        let (bid, ask) = pool.quote(Dec::parse(size)?)?;
        Ok(json!({"size": size, "source_time_ms": pool.source, "bid": bid.view(), "ask": ask.view()}))
    }).collect::<Result<Vec<_>>>()?;
    Ok(json!({
        "status": freshness(pool.source, now), "source_time_ms": pool.source,
        "time_basis": TIME_BASIS, "fee": pool.fee(), "quotes": quotes,
        "base_reserve": text(pool.base), "quote_reserve": text(pool.counter),
        "curve": "constant_product",
    }))
}

pub(super) fn quotes(now: i64, latest: i64, size: Dec, window: i64) -> Result<Value> {
    let pool = Pool::mock(latest)?;
    let mid = pool.mid()?;
    let mut ranking = Vec::new();
    let mut points = Vec::new();
    for time in sample_times(latest, window) {
        let snapshot = Pool::mock(time)?;
        let status = freshness(snapshot.source, if time == latest { now } else { time });
        let (bid, ask) = if status == "ok" {
            snapshot.quote(size)?
        } else {
            (Quote::Unavailable(status), Quote::Unavailable(status))
        };
        if time == latest
            && let (Quote::Priced { net: bid, .. }, Quote::Priced { net: ask, .. }) = (&bid, &ask)
        {
            ranking.push(ranking_row(ID, snapshot.source, *bid, *ask, mid)?);
        }
        points.push(json!({
            "sample_time_ms": time, "source_time_ms": snapshot.source, "time_basis": TIME_BASIS,
            "bid": bid.view(), "ask": ask.view(),
        }));
    }
    let mut venues = vec![json!({"venue": ID, "fee": pool.fee(), "points": points})];
    for venue in evm_quotes::market_venue_ids() {
        let (series, row) = pamm::quote_history(venue, now, latest, size, window, mid)?;
        venues.push(series);
        ranking.extend(row);
    }
    ranking.sort_by(|(left, _), (right, _)| left.compare(right));
    let ranking: Vec<_> = ranking.into_iter().map(|(_, row)| row).collect();
    Ok(json!({
        "pair": evm_quotes::MOCK_PAIR, "size": text(size), "window_ms": window,
        "reference_mid": pool.reference(now, mid), "venues": venues, "ranking": ranking,
    }))
}

pub(super) fn depth(now: i64, latest: i64) -> Result<Value> {
    let pool = Pool::mock(latest)?;
    let mid = pool.mid()?;
    let mut venues = vec![json!({
        "venue": ID, "status": freshness(pool.source, now), "source_time_ms": pool.source,
        "time_basis": TIME_BASIS, "fee": pool.fee(),
        "bids": pool.depth_side(mid, false)?, "asks": pool.depth_side(mid, true)?,
    })];
    venues.extend(evm_quotes::market_venue_ids().map(|venue| {
        json!({
            "venue": venue, "status": "not_supported", "bids": [], "asks": [],
        })
    }));
    Ok(
        json!({"pair": evm_quotes::MOCK_PAIR, "reference_mid": pool.reference(now, mid), "venues": venues}),
    )
}
