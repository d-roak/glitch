//! ABI fixtures and decoding for the two offline WETH/USDC pools.

use std::ops::RangeInclusive;

use num_bigint::BigUint;

use super::{Result, Value, json};
use crate::evm_quotes::{
    self, Failure, Read,
    v3::{Boundary, Direction, Path},
};

const BLOCK: &str = "0x17d7840";
const POOL: &str = "0x0000000000000000000000000000000000000001";
const SLOT0: &str = "0x3850c7bd";
const LIQUIDITY: &str = "0x1a686502";
const FEE: &str = "0xddca3f43";
const SPACING: &str = "0xd0c93a7c";
const BITMAP: &str = "0x5339c296";
const TICKS: &str = "0xf30dba93";
const RESERVES: &str = "0x0902f1ac";

pub(in crate::markets) fn words(data: &str, count: usize) -> Result<Vec<BigUint>> {
    let data = data.strip_prefix("0x").ok_or("missing ABI hex prefix")?;
    if data.len() != 64 * count || !data.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("invalid ABI word length or digits".into());
    }
    let (words, _) = data.as_bytes().as_chunks::<64>();
    words
        .iter()
        .map(|word| BigUint::parse_bytes(word, 16).ok_or_else(|| "invalid ABI word".into()))
        .collect()
}

fn encode(values: impl IntoIterator<Item = BigUint>) -> String {
    let mut result = String::from("0x");
    for value in values {
        result.push_str(&format!("{value:064x}"));
    }
    result
}

fn signed(value: i128) -> BigUint {
    if value < 0 {
        (BigUint::from(1u8) << 256usize) - value.unsigned_abs()
    } else {
        BigUint::from(value.unsigned_abs())
    }
}

fn decode_signed(word: BigUint) -> Result<i128> {
    if !word.bit(255) {
        return Ok(i128::try_from(word)?);
    }
    let magnitude = u128::try_from((BigUint::from(1u8) << 256usize) - word)?;
    Ok(if magnitude == 1u128 << 127 {
        i128::MIN
    } else {
        -i128::try_from(magnitude)?
    })
}

fn argument(selector: &str, value: i32) -> String {
    format!("{selector}{:064x}", signed(i128::from(value)))
}

fn mock_rpc(request: Value, usdc: u64) -> evm_quotes::RpcResult<Value> {
    let data = request
        .pointer("/params/0/data")
        .and_then(Value::as_str)
        .ok_or(Failure::InvalidConfiguration)?;
    if request.get("method").and_then(Value::as_str) != Some("eth_call")
        || request.pointer("/params/1").and_then(Value::as_str) != Some(BLOCK)
        || request.pointer("/params/0/to").and_then(Value::as_str) != Some(POOL)
    {
        return Err(Failure::InvalidConfiguration);
    }
    let value = match data {
        RESERVES => {
            encode([u128::from(usdc) * 1_000_000, 1_000 * 10u128.pow(18), 0].map(BigUint::from))
        }
        SLOT0 => encode([
            sqrt_at_tick(198_079),
            198_079u32.into(),
            0u32.into(),
            1u32.into(),
            1u32.into(),
            0u32.into(),
            1u32.into(),
        ]),
        LIQUIDITY => encode([4_000_000_000_000_000_000u128.into()]),
        FEE => encode([3000u32.into()]),
        SPACING => encode([60u32.into()]),
        _ if data == format!("{BITMAP}{:064x}", 12u32) => encode([[218usize, 228, 230, 238]
            .into_iter()
            .map(|bit| BigUint::from(1u8) << bit)
            .sum()]),
        _ if data.starts_with(TICKS) => {
            let at = data
                .get(TICKS.len()..)
                .and_then(|hex| i32::from_str_radix(hex, 16).ok());
            let net: i128 = match at {
                Some(197_400) => 3_000_000_000_000_000_000,
                Some(198_000) => 1_000_000_000_000_000_000,
                Some(198_120) => -1_000_000_000_000_000_000,
                Some(198_600) => -3_000_000_000_000_000_000,
                _ => return Err(Failure::InvalidConfiguration),
            };
            encode([
                net.unsigned_abs().into(),
                signed(net),
                0u32.into(),
                0u32.into(),
                0u32.into(),
                0u32.into(),
                0u32.into(),
                1u32.into(),
            ])
        }
        _ => return Err(Failure::InvalidConfiguration),
    };
    Ok(json!({"jsonrpc":"2.0", "id":1, "result":value}))
}

fn call(
    rpc: &mut impl FnMut(Value) -> evm_quotes::RpcResult<Value>,
    data: &str,
    count: usize,
) -> Result<Vec<BigUint>> {
    let reply = evm_quotes::read(rpc, Read::Call, json!([{"to":POOL, "data":data}, BLOCK]))
        .map_err(|error| format!("pool RPC: {error:?}"))?;
    words(reply.as_str().ok_or("expected eth_call hex result")?, count)
}

pub(super) fn reserves(usdc: u64) -> Result<(BigUint, BigUint)> {
    let reply = evm_quotes::read(
        &mut |request| mock_rpc(request, usdc),
        Read::Call,
        json!([{"to": POOL, "data": RESERVES}, BLOCK]),
    )
    .map_err(|error| format!("pool RPC: {error:?}"))?;
    decode_reserves(reply.as_str().ok_or("expected eth_call hex result")?)
}

pub(in crate::markets) fn decode_reserves(data: &str) -> Result<(BigUint, BigUint)> {
    let [counter, base, timestamp]: [_; 3] = words(data, 3)?
        .try_into()
        .map_err(|_| "invalid reserves reply")?;
    if !(1..=112).contains(&base.bits())
        || !(1..=112).contains(&counter.bits())
        || timestamp.bits() > 32
    {
        return Err("invalid v2 reserves".into());
    }
    Ok((base, counter))
}

pub(super) fn concentrated() -> Result<(Path, Path)> {
    decode_concentrated(&mut |request| mock_rpc(request, 0), 12..=12)
}

fn decode_concentrated(
    rpc: &mut impl FnMut(Value) -> evm_quotes::RpcResult<Value>,
    window: RangeInclusive<i32>,
) -> Result<(Path, Path)> {
    let [start, tick, ..]: [_; 7] = call(rpc, SLOT0, 7)?
        .try_into()
        .map_err(|_| "invalid slot0 reply")?;
    let tick = i32::try_from(decode_signed(tick)?)?;
    let liquidity = u128::try_from(call(rpc, LIQUIDITY, 1)?.pop().ok_or("missing liquidity")?)?;
    let fee_pips = u32::try_from(call(rpc, FEE, 1)?.pop().ok_or("missing fee")?)?;
    let spacing = i32::try_from(call(rpc, SPACING, 1)?.pop().ok_or("missing tick spacing")?)?;

    if !(1..=16_383).contains(&spacing)
        || !(-887_272..887_272).contains(&tick)
        || start < sqrt_at_tick(tick)
        || start > sqrt_at_tick(tick + 1)
    {
        return Err("invalid current tick, price or tick spacing".into());
    }
    let current_word = tick.div_euclid(spacing * 256);
    if !window.contains(&current_word) || i64::from(*window.end()) - i64::from(*window.start()) >= 8
    {
        return Err("invalid bitmap window".into());
    }
    if i64::from(*window.start()) * 256 * i64::from(spacing) <= -887_272
        || (i64::from(*window.end()) * 256 + 255) * i64::from(spacing) >= 887_272
    {
        return Err("bitmap window reaches the v3 price limit".into());
    }
    let (mut lower, mut upper) = (Vec::new(), Vec::new());
    for word in window {
        let bitmap = call(rpc, &argument(BITMAP, word), 1)?
            .pop()
            .ok_or("missing bitmap")?;
        for bit in 0..256 {
            let index = (word * 256 + i32::try_from(bit)?) * spacing;
            let initialized = bitmap.bit(bit);
            // The on-chain loop rounds at bitmap edges even if they have no
            // initialized tick. Retain the directional edge within each word.
            let below = index <= tick;
            if !initialized && bit != if below { 0 } else { 255 } {
                continue;
            }
            let liquidity_net = if initialized {
                tick_liquidity(rpc, index)?
            } else {
                0
            };
            let boundary = Boundary {
                sqrt_price: sqrt_at_tick(index),
                liquidity_net,
            };
            if below {
                lower.push(boundary);
            } else {
                upper.push(boundary);
            }
        }
    }
    lower.reverse();
    let buy = Path {
        start: start.clone(),
        liquidity,
        fee_pips,
        direction: Direction::ZeroForOne,
        boundaries: lower,
    };
    let sell = Path {
        start,
        liquidity,
        fee_pips,
        direction: Direction::OneForZero,
        boundaries: upper,
    };
    for path in [&buy, &sell] {
        path.validate_closed()
            .map_err(|error| format!("invalid liquidity path: {error:?}"))?;
    }
    Ok((buy, sell))
}

fn tick_liquidity(
    rpc: &mut impl FnMut(Value) -> evm_quotes::RpcResult<Value>,
    index: i32,
) -> Result<i128> {
    let [gross, net, _, _, _, _, _, initialized]: [_; 8] = call(rpc, &argument(TICKS, index), 8)?
        .try_into()
        .map_err(|_| "invalid ticks reply")?;
    let net = decode_signed(net)?;
    if initialized != BigUint::from(1u8)
        || !(1..=128).contains(&gross.bits())
        || gross < BigUint::from(net.unsigned_abs())
    {
        return Err("invalid initialized tick".into());
    }
    Ok(net)
}

// Q128.128 factors for inverse square roots of successive powers of 1.0001,
// matching the v3 TickMath fixed-point constants and final rounding.
fn sqrt_at_tick(tick: i32) -> BigUint {
    const FACTORS: [u128; 20] = [
        0xfffcb933bd6fad37aa2d162d1a594001,
        0xfff97272373d413259a46990580e213a,
        0xfff2e50f5f656932ef12357cf3c7fdcc,
        0xffe5caca7e10e4e61c3624eaa0941cd0,
        0xffcb9843d60f6159c9db58835c926644,
        0xff973b41fa98c081472e6896dfb254c0,
        0xff2ea16466c96a3843ec78b326b52861,
        0xfe5dee046a99a2a811c461f1969c3053,
        0xfcbe86c7900a88aedcffc83b479aa3a4,
        0xf987a7253ac413176f2b074cf7815e54,
        0xf3392b0822b70005940c7a398e4b70f3,
        0xe7159475a2c29b7443b29c7fa6e889d9,
        0xd097f3bdfd2022b8845ad8f792aa5825,
        0xa9f746462d870fdf8a65dc1f90e061e5,
        0x70d869a156d2a1b890bb3df62baf32f7,
        0x31be135f97d08fd981231505542fcfa6,
        0x9aa508b5b7a84e1c677de54f3e99bc9,
        0x5d6af8dedb81196699c329225ee604,
        0x2216e584f5fa1ea926041bedfe98,
        0x48a170391f7dc42444e8fa2,
    ];
    let mut ratio = BigUint::from(1u8) << 128usize;
    for (bit, factor) in FACTORS.into_iter().enumerate() {
        if tick.unsigned_abs() & (1 << bit) != 0 {
            ratio = (ratio * factor) >> 128usize;
        }
    }
    if tick > 0 {
        ratio = ((BigUint::from(1u8) << 256usize) - 1u8) / ratio;
    }
    (ratio + u32::MAX) >> 32usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_abi_word_and_inconsistent_tick_state() {
        assert!(words("0x01", 1).is_err());
        let reply = |request: Value| {
            let mut response = mock_rpc(request.clone(), 0)?;
            if request.pointer("/params/0/data").and_then(Value::as_str) == Some(LIQUIDITY) {
                response = json!({"jsonrpc":"2.0","id":1,"result":encode([1u32.into()])});
            }
            Ok(response)
        };
        assert!(decode_concentrated(&mut { reply }, 12..=12).is_err());
    }
}
