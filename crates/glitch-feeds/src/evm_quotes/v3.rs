//! Exact-input replay over a bounded, predecoded v3 swap path.

use num_bigint::BigUint;
use serde_json::{Value, json};

use super::{ETH, Failure, RpcResult, USDC};

const FEE_DENOMINATOR: u32 = 1_000_000;

#[derive(Clone, Copy)]
pub(crate) enum Direction {
    ZeroForOne,
    OneForZero,
}

impl Direction {
    fn zero_for_one(self) -> bool {
        matches!(self, Self::ZeroForOne)
    }
}

/// A swap-loop boundary, including uninitialized bitmap-word boundaries.
/// Liquidity delta uses the pool's increasing-price convention.
#[derive(Clone)]
pub(crate) struct Boundary {
    pub(crate) sqrt_price: BigUint,
    pub(crate) liquidity_net: i128,
}

struct Step {
    sqrt_price: BigUint,
    input: BigUint,
    output: BigUint,
    fee: BigUint,
}

fn ceil_div(numerator: BigUint, denominator: &BigUint) -> BigUint {
    (numerator + denominator - 1u32) / denominator
}

fn delta(a: &BigUint, b: &BigUint, liquidity: &BigUint, token0: bool, round_up: bool) -> BigUint {
    let q96 = BigUint::from(1u32) << 96;
    let numerator = liquidity * (a.max(b) - a.min(b));
    let (numerator, denominator) = if token0 {
        (numerator * &q96, a * b)
    } else {
        (numerator, q96)
    };
    if round_up {
        ceil_div(numerator, &denominator)
    } else {
        numerator / denominator
    }
}

fn next_price(
    start: &BigUint,
    liquidity: &BigUint,
    input: &BigUint,
    direction: Direction,
) -> BigUint {
    let scaled_liquidity = liquidity << 96usize;
    if direction.zero_for_one() {
        let product = input * start;
        let denominator = &scaled_liquidity + product;
        if denominator.bits() <= 256 {
            ceil_div(&scaled_liquidity * start, &denominator)
        } else {
            // SqrtPriceMath uses this rounding path when either uint256 operation overflows.
            ceil_div(
                scaled_liquidity.clone(),
                &(scaled_liquidity / start + input),
            )
        }
    } else {
        start + (input << 96usize) / liquidity
    }
}

fn step(
    start: &BigUint,
    target: &BigUint,
    liquidity: u128,
    fee_pips: u32,
    direction: Direction,
    remaining: &BigUint,
) -> Step {
    let liquidity = BigUint::from(liquidity);
    let net_pips = BigUint::from(FEE_DENOMINATOR - fee_pips);
    let available = remaining * &net_pips / FEE_DENOMINATOR;
    let token0 = direction.zero_for_one();
    let target_input = delta(start, target, &liquidity, token0, true);
    let sqrt_price = if available >= target_input {
        target.clone()
    } else {
        next_price(start, &liquidity, &available, direction)
    };
    let input = delta(start, &sqrt_price, &liquidity, token0, true);
    let output = delta(start, &sqrt_price, &liquidity, !token0, false);
    let fee = if sqrt_price == *target {
        ceil_div(&input * fee_pips, &net_pips)
    } else {
        remaining - &input
    };
    Step {
        sqrt_price,
        input,
        output,
        fee,
    }
}

// Exact output of token1 (WETH) in the zero-for-one direction.
fn exact_token1_out_step(
    start: &BigUint,
    target: &BigUint,
    liquidity: u128,
    fee_pips: u32,
    remaining: &BigUint,
) -> Step {
    let liquidity = BigUint::from(liquidity);
    let at_target = delta(start, target, &liquidity, false, false);
    let sqrt_price = if remaining >= &at_target {
        target.clone()
    } else {
        start - ceil_div(remaining << 96usize, &liquidity)
    };
    let input = delta(start, &sqrt_price, &liquidity, true, true);
    let output = delta(start, &sqrt_price, &liquidity, false, false).min(remaining.clone());
    let fee = ceil_div(
        &input * fee_pips,
        &BigUint::from(FEE_DENOMINATOR - fee_pips),
    );
    Step {
        sqrt_price,
        input,
        output,
        fee,
    }
}

#[derive(Clone, Default)]
pub(crate) struct Amounts {
    pub(crate) input: BigUint,
    pub(crate) output: BigUint,
    fee: BigUint,
}

impl Amounts {
    fn add(&mut self, step: &Step) {
        self.input += &step.input + &step.fee;
        self.output += &step.output;
        self.fee += &step.fee;
    }

    fn view(&self, price: &BigUint) -> Value {
        json!({
            "amount_in_atomic": self.input.to_string(),
            "amount_out_atomic": self.output.to_string(),
            "pool_fee_atomic": self.fee.to_string(),
            "sqrt_price_x96": price.to_string(),
        })
    }
}

#[derive(Clone)]
pub(crate) struct Path {
    pub(crate) start: BigUint,
    pub(crate) liquidity: u128,
    pub(crate) fee_pips: u32,
    pub(crate) direction: Direction,
    pub(crate) boundaries: Vec<Boundary>,
}

impl Path {
    fn validate(&self) -> RpcResult<()> {
        let min = BigUint::from(4_295_128_739u64);
        let max: BigUint = "1461446703485210103287273052203988822378723970342"
            .parse()
            .map_err(|_| Failure::InvalidConfiguration)?;
        let valid_price = |price: &BigUint| price > &min && price < &max;
        if !valid_price(&self.start)
            || self.fee_pips >= FEE_DENOMINATOR
            || self.boundaries.is_empty()
            || self.boundaries.len() > 256
        {
            return Err(Failure::InvalidConfiguration);
        }
        let mut previous = &self.start;
        let mut liquidity = self.liquidity;
        for (index, boundary) in self.boundaries.iter().enumerate() {
            let price = &boundary.sqrt_price;
            let order = if self.direction.zero_for_one() {
                price.cmp(previous)
            } else {
                previous.cmp(price)
            };
            if !valid_price(price) || !(order.is_lt() || index == 0 && order.is_eq()) {
                return Err(Failure::InvalidConfiguration);
            }
            liquidity = self.cross(liquidity, boundary)?;
            previous = price;
        }
        Ok(())
    }

    pub(crate) fn validate_closed(&self) -> RpcResult<()> {
        self.validate()?;
        let liquidity = self
            .boundaries
            .iter()
            .try_fold(self.liquidity, |liquidity, boundary| {
                self.cross(liquidity, boundary)
            })?;
        if liquidity != 0 {
            return Err(Failure::InvalidConfiguration);
        }
        Ok(())
    }

    fn cross(&self, liquidity: u128, boundary: &Boundary) -> RpcResult<u128> {
        let net = boundary.liquidity_net;
        if (net < 0) ^ self.direction.zero_for_one() {
            liquidity.checked_sub(net.unsigned_abs())
        } else {
            liquidity.checked_add(net.unsigned_abs())
        }
        .ok_or(Failure::InvalidConfiguration)
    }

    /// Trace exact-base swaps for the WETH (token1) market.
    pub(crate) fn trace(&self, limit: Option<u128>) -> RpcResult<Vec<(Amounts, BigUint)>> {
        self.swap(limit, self.direction.zero_for_one())
    }

    /// Collect every boundary for depth, or return the single terminal quote
    /// after filling the entire specified amount. An exhausted path has no quote.
    fn swap(&self, limit: Option<u128>, exact_out: bool) -> RpcResult<Vec<(Amounts, BigUint)>> {
        self.validate()?;
        let mut liquidity = self.liquidity;
        let mut start = &self.start;
        let mut amounts = Amounts::default();
        let mut points = Vec::new();
        // Larger than any amount required by a single step in a validated path.
        let unlimited = (BigUint::from(1u32) << 255usize) - 1u32;
        let mut remaining = limit.map_or(unlimited, BigUint::from);
        for boundary in &self.boundaries {
            let step = if exact_out {
                exact_token1_out_step(
                    start,
                    &boundary.sqrt_price,
                    liquidity,
                    self.fee_pips,
                    &remaining,
                )
            } else {
                step(
                    start,
                    &boundary.sqrt_price,
                    liquidity,
                    self.fee_pips,
                    self.direction,
                    &remaining,
                )
            };
            amounts.add(&step);
            if limit.is_some() {
                if exact_out {
                    remaining -= &step.output;
                } else {
                    remaining -= &step.input + &step.fee;
                }
                if remaining.bits() == 0 {
                    points.push((amounts, step.sqrt_price));
                    break;
                }
            } else {
                points.push((amounts.clone(), step.sqrt_price));
            }
            liquidity = self.cross(liquidity, boundary)?;
            start = &boundary.sqrt_price;
        }
        Ok(points)
    }

    fn walk(&self, limit: Option<u128>) -> RpcResult<Value> {
        let points = self.swap(limit, false)?;
        let mut views = points
            .into_iter()
            .map(|(amounts, price)| amounts.view(&price));
        Ok(if limit.is_some() {
            if let Some(quote) = views.next() {
                json!({"status": "quoted", "quote": quote})
            } else {
                json!({"status": "unavailable", "reason": "tick_window_exhausted"})
            }
        } else {
            json!(views.collect::<Vec<_>>())
        })
    }
}

pub(super) fn mock_view(batch: &super::QuoteBatch<'_>) -> RpcResult<Value> {
    let start = BigUint::from(20_000u32) << 96usize;
    let liquidity = 400_000_000_000_000u128;
    let fee_pips = 3000;
    let directions = [
        (
            Direction::ZeroForOne,
            USDC,
            ETH,
            [
                (
                    1_583_006_913_070_903_104_376_321_276_546_258u128,
                    100_000_000_000_000i128,
                ),
                (1_578_265_245_468_595_147_975_671_034_250_002, 0),
            ],
            [1_000_000, 30_000_000, 250_000_000_000],
        ),
        (
            Direction::OneForZero,
            ETH,
            USDC,
            [
                (
                    1_587_762_826_321_536_226_451_195_522_953_314,
                    75_000_000_000_000,
                ),
                (1_592_533_028_019_465_936_304_495_901_317_711, 0),
            ],
            [
                1_000_000_000_000_000,
                25_000_000_000_000_000,
                100_000_000_000_000_000_000,
            ],
        ),
    ];
    let mut sides = Vec::new();
    for (direction, token_in, token_out, boundaries, sizes) in directions {
        let path = Path {
            start: start.clone(),
            liquidity,
            fee_pips,
            direction,
            boundaries: boundaries
                .into_iter()
                .map(|(price, liquidity_net)| Boundary {
                    sqrt_price: BigUint::from(price),
                    liquidity_net,
                })
                .collect(),
        };
        let quotes = sizes.into_iter().map(|size| {
            Ok(json!({"requested_amount_in_atomic": size.to_string(), "sample": path.walk(Some(size))?}))
        }).collect::<RpcResult<Vec<_>>>()?;
        sides.push(json!({
            "token_in": token_in, "token_out": token_out, "quotes": quotes, "depth": path.walk(None)?,
        }));
    }
    Ok(json!({
        "venue": "mock-v3", "kind": "amm", "curve": "concentrated_liquidity",
        "block": batch.block, "source_time_ms": batch.source_time_ms,
        "fee_pips": fee_pips, "gas_status": "not_supported",
        "reference_sqrt_price_x96": start.to_string(), "sides": sides,
    }))
}

#[cfg(test)]
mod tests;
