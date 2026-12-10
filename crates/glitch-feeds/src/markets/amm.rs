pub(super) mod state;

use num_bigint::BigUint;

use super::{
    Dec, MINUTE, Quote, ROUND, Result, Value, evm_quotes, freshness, json, offset_bps, pamm,
    ranking_row, sample_times, text,
};
use crate::evm_quotes::v3::Path;

pub(super) const ID: &str = "mock-amm";
pub(super) const V3_ID: &str = "mock-v3";
pub(super) const SIZES: [&str; 5] = ["0.01", "0.1", "1", "10", "100"];
const TIME_BASIS: &str = "synthetic_snapshot";

pub(super) fn metadata(id: &str) -> Value {
    json!({
        "id": id, "kind": "amm", "symbol": evm_quotes::MOCK_PAIR,
        "instrument": "spot", "native_quote_currency": "USDC",
    })
}

pub(super) fn decimal_units(amount: &BigUint, decimals: usize) -> Result<Dec> {
    let digits = format!("{amount:0width$}", width = decimals + 1);
    let (whole, fraction) = digits.split_at(digits.len() - decimals);
    Ok(Dec::parse(&format!("{whole}.{fraction}"))?)
}

fn base_units(size: Dec) -> Result<u128> {
    // The market query accepts up to eight fractional digits, so conversion
    // to eighteen WETH decimals is exact even when Dec displays an exponent.
    let scale = Dec::parse("1000000000000000000")?;
    Ok(text(size.mul_round(&scale, 0, ROUND)?).parse()?)
}

fn price_ratio(numerator: BigUint, denominator: &BigUint) -> Result<Dec> {
    // Rescale USDC/WETH atomic ratios to human prices with eight decimal places.
    let scaled = numerator * 10u128.pow(20);
    decimal_units(&((&scaled * 2u8 + denominator) / (denominator * 2u8)), 8)
}

fn fee(pips: u32) -> Result<Value> {
    let bps = text(decimal_units(&BigUint::from(pips), 2)?);
    Ok(json!({"kind": "pool_input_fee", "bps": bps,
        "label": format!("MOCK pool input fee · {bps} bps · excludes gas")}))
}

pub(super) struct Pool {
    pub(super) base: BigUint,
    pub(super) counter: BigUint,
    pub(super) source: i64,
}

impl Pool {
    fn mock(time: i64) -> Result<Self> {
        Self::new(
            2_500_000 + u64::try_from((time / MINUTE).rem_euclid(61))? * 100,
            time,
        )
    }

    pub(super) fn new(usdc: u64, source: i64) -> Result<Self> {
        let (base, counter) = state::reserves(usdc)?;
        Ok(Self {
            base,
            counter,
            source,
        })
    }

    fn reference(&self, now: i64, mid: Dec) -> Value {
        json!({
            "venue": ID, "price": text(mid), "source_time_ms": self.source,
            "time_basis": TIME_BASIS, "status": freshness(self.source, now),
        })
    }

    pub(super) fn mid(&self) -> Result<Dec> {
        price_ratio(self.counter.clone(), &self.base)
    }

    pub(super) fn quote(&self, size: Dec) -> Result<(Quote, Quote)> {
        let base = BigUint::from(base_units(size)?);
        let sell = |multiplier: u32| {
            let input = &base * multiplier;
            &self.counter * &input / (&self.base * 1000u32 + input)
        };
        let bid = priced(sell(997), sell(1000), &base)?;
        let ask = if base < self.base {
            let buy = |multiplier: u32| {
                // V2 getAmountIn always adds one, including exact divisions.
                &self.counter * &base * 1000u32 / ((&self.base - &base) * multiplier) + 1u32
            };
            priced(buy(997), buy(1000), &base)?
        } else {
            Quote::Insufficient(size_on_api(&(&self.base - 1u8))?)
        };
        Ok((bid, ask))
    }

    pub(super) fn depth_side(&self, mid: Dec, buy: bool) -> Result<Vec<Value>> {
        let mut points = Vec::new();
        for size in SIZES {
            let size = Dec::parse(size)?;
            let units = BigUint::from(base_units(size)?);
            if buy && units >= self.base {
                break;
            }
            let remaining = if buy {
                &self.base - units
            } else {
                &self.base + units
            };
            let price = price_ratio(&self.base * &self.counter, &(&remaining * &remaining))?;
            points.push(depth_point(size, price, mid)?);
        }
        Ok(points)
    }
}

fn priced(net: BigUint, gross: BigUint, base: &BigUint) -> Result<Quote> {
    if net.bits() == 0 {
        return Ok(Quote::Unavailable("not_supported"));
    }
    let net = price_ratio(net, base)?;
    if net.compare(&Dec::parse("0")?).is_eq() {
        return Ok(Quote::Unavailable("not_supported"));
    }
    Ok(Quote::Priced {
        net,
        gross: price_ratio(gross, base)?,
    })
}

fn size_on_api(base: &BigUint) -> Result<Dec> {
    decimal_units(&(base / 10u64.pow(10)), 8)
}

fn depth_point(size: Dec, price: Dec, mid: Dec) -> Result<Value> {
    Ok(json!({
        "offset_bps": text(offset_bps(price.checked_sub(&mid)?, mid)?),
        "price": text(price), "cumulative_size": text(size),
    }))
}

struct Concentrated {
    buy: Path,
    sell: Path,
}

impl Concentrated {
    fn mock() -> Result<Self> {
        let (buy, sell) = state::concentrated()?;
        Ok(Self { buy, sell })
    }

    fn side(&self, path: &Path, size: u128, buy: bool) -> Result<Quote> {
        let run = |path: &Path, limit| {
            path.trace(limit)
                .map_err(|error| format!("pool swap: {error:?}"))
        };
        let Some((net, _)) = run(path, Some(size))?.pop() else {
            let (total, _) = run(path, None)?.pop().ok_or("missing depth")?;
            return Ok(Quote::Insufficient(size_on_api(if buy {
                &total.output
            } else {
                &total.input
            })?));
        };
        let gross_path = Path {
            fee_pips: 0,
            ..path.clone()
        };
        let Some((gross, _)) = run(&gross_path, Some(size))?.pop() else {
            // A fee-inclusive sell can fit even when the same fee-free input
            // exceeds the fixture's supported liquidity.
            let net = if buy { net.input } else { net.output };
            return Ok(Quote::NetOnly(price_ratio(net, &size.into())?));
        };
        let (net, gross) = if buy {
            (net.input, gross.input)
        } else {
            (net.output, gross.output)
        };
        priced(net, gross, &size.into())
    }

    fn quote(&self, size: Dec) -> Result<(Quote, Quote)> {
        let size = base_units(size)?;
        Ok((
            self.side(&self.sell, size, false)?,
            self.side(&self.buy, size, true)?,
        ))
    }

    fn depth_side(&self, mid: Dec, buy: bool) -> Result<Vec<Value>> {
        let path = if buy { &self.buy } else { &self.sell };
        let path = Path {
            fee_pips: 0,
            ..path.clone()
        };
        let mut points = Vec::new();
        let mut previous = BigUint::default();
        for (total, sqrt) in path
            .trace(None)
            .map_err(|error| format!("pool depth: {error:?}"))?
        {
            let base = if buy { total.output } else { total.input };
            if base > previous {
                let price = price_ratio(BigUint::from(1u8) << 192usize, &(&sqrt * &sqrt))?;
                points.push(depth_point(decimal_units(&base, 18)?, price, mid)?);
                previous = base;
            }
        }
        Ok(points)
    }
}

pub(super) fn ladder(id: &str, now: i64, latest: i64) -> Result<Value> {
    let quote_rows = |quote: &dyn Fn(Dec) -> Result<(Quote, Quote)>| -> Result<Vec<Value>> {
        SIZES.into_iter().map(|size| {
            let (bid, ask) = quote(Dec::parse(size)?)?;
            Ok(json!({"size": size, "source_time_ms": latest, "bid": bid.view(), "ask": ask.view()}))
        }).collect()
    };
    let status = freshness(latest, now);
    if id == V3_ID {
        let pool = Concentrated::mock()?;
        return Ok(json!({
            "status": status, "source_time_ms": latest, "time_basis": TIME_BASIS,
            "curve": "concentrated_liquidity", "fee": fee(pool.buy.fee_pips)?,
            "quotes": quote_rows(&|size| pool.quote(size))?,
        }));
    }
    let pool = Pool::mock(latest)?;
    Ok(json!({
        "status": status, "source_time_ms": latest, "time_basis": TIME_BASIS,
        "curve": "constant_product", "fee": fee(3000)?,
        "quotes": quote_rows(&|size| pool.quote(size))?,
        "base_reserve": text(decimal_units(&pool.base, 18)?),
        "quote_reserve": text(decimal_units(&pool.counter, 6)?),
    }))
}

pub(super) fn quotes(now: i64, latest: i64, size: Dec, window: i64) -> Result<Value> {
    let pool = Pool::mock(latest)?;
    let mid = pool.mid()?;
    let mut ranking = Vec::new();
    let mut venues = Vec::new();
    let concentrated = Concentrated::mock()?;
    let v3_quote = concentrated.quote(size)?;
    for (id, pips) in [(ID, 3000), (V3_ID, concentrated.buy.fee_pips)] {
        let mut points = Vec::new();
        for time in sample_times(latest, window) {
            let status = freshness(time, if time == latest { now } else { time });
            let (bid, ask) = if status != "ok" {
                (Quote::Unavailable(status), Quote::Unavailable(status))
            } else if id == V3_ID {
                v3_quote
            } else {
                Pool::mock(time)?.quote(size)?
            };
            if time == latest
                && let (Some(bid), Some(ask)) = (bid.net(), ask.net())
            {
                ranking.push(ranking_row(id, time, bid, ask, mid)?);
            }
            points.push(json!({
                "sample_time_ms": time, "source_time_ms": time, "time_basis": TIME_BASIS,
                "bid": bid.view(), "ask": ask.view(),
            }));
        }
        venues.push(json!({"venue": id, "fee": fee(pips)?, "points": points}));
    }
    let v3 = venues.pop().ok_or("missing v3 quote series")?;
    for venue in evm_quotes::market_venue_ids() {
        let (series, row) = pamm::quote_history(venue, now, latest, size, window, mid)?;
        venues.push(series);
        ranking.extend(row);
    }
    venues.push(v3);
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
        "time_basis": TIME_BASIS, "fee": fee(3000)?,
        "bids": pool.depth_side(mid, false)?, "asks": pool.depth_side(mid, true)?,
    })];
    venues.extend(evm_quotes::market_venue_ids().map(|venue| {
        json!({
            "venue": venue, "status": "not_supported", "bids": [], "asks": [],
        })
    }));
    let concentrated = Concentrated::mock()?;
    venues.push(json!({
        "venue": V3_ID, "status": freshness(latest, now), "source_time_ms": latest,
        "time_basis": TIME_BASIS, "fee": fee(concentrated.buy.fee_pips)?,
        "bids": concentrated.depth_side(mid, false)?, "asks": concentrated.depth_side(mid, true)?,
    }));
    Ok(
        json!({"pair": evm_quotes::MOCK_PAIR, "reference_mid": pool.reference(now, mid), "venues": venues}),
    )
}
