//! Exact-input replay over a bounded, predecoded v3 swap path.

use num_bigint::BigUint;
use serde_json::{Value, json};

use super::{ETH, Failure, RpcResult, USDC};

const FEE_DENOMINATOR: u32 = 1_000_000;

#[derive(Clone, Copy)]
enum Direction {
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
struct Boundary {
    sqrt_price: BigUint,
    liquidity_net: i128,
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

#[derive(Default)]
struct Amounts {
    input: BigUint,
    output: BigUint,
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

struct Path {
    start: BigUint,
    liquidity: u128,
    fee_pips: u32,
    direction: Direction,
    boundaries: Vec<Boundary>,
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

    fn cross(&self, liquidity: u128, boundary: &Boundary) -> RpcResult<u128> {
        let net = boundary.liquidity_net;
        if (net < 0) ^ self.direction.zero_for_one() {
            liquidity.checked_sub(net.unsigned_abs())
        } else {
            liquidity.checked_add(net.unsigned_abs())
        }
        .ok_or(Failure::InvalidConfiguration)
    }

    /// With no input limit, accumulate depth at each boundary.
    /// A finite quote is available only if the supplied path consumes all input.
    fn walk(&self, limit: Option<u128>) -> RpcResult<Value> {
        self.validate()?;
        let mut liquidity = self.liquidity;
        let mut start = &self.start;
        let mut amounts = Amounts::default();
        let mut depth = Vec::new();
        // 2^255-1 is greater than the maximum input required by any single
        // step with uint128 liquidity and the validated price and fee bounds.
        let unlimited = (BigUint::from(1u32) << 255usize) - 1u32;
        let mut remaining = limit.map_or(unlimited.clone(), BigUint::from);
        for boundary in &self.boundaries {
            let step = step(
                start,
                &boundary.sqrt_price,
                liquidity,
                self.fee_pips,
                self.direction,
                &remaining,
            );
            amounts.add(&step);
            if limit.is_some() {
                remaining -= &step.input + &step.fee;
                if remaining.bits() == 0 {
                    return Ok(
                        json!({"status": "quoted", "quote": amounts.view(&step.sqrt_price)}),
                    );
                }
            } else {
                depth.push(amounts.view(&step.sqrt_price));
            }
            liquidity = self.cross(liquidity, boundary)?;
            start = &boundary.sqrt_price;
        }
        Ok(if limit.is_some() {
            json!({"status": "unavailable", "reason": "tick_window_exhausted"})
        } else {
            json!(depth)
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
