//! ABI decoding for captured WETH/USDC v2 pool replies.

use num_bigint::BigUint;

use super::Result;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_abi_words_and_reserves() {
        assert!(words("0x01", 1).is_err());
        let word = |value: u128| format!("{value:064x}");
        let reply = format!(
            "0x{}{}{}",
            word(2_500_000_000_000),
            word(10u128.pow(21)),
            word(1)
        );
        assert!(decode_reserves(&reply).is_ok());
        let zero = format!("0x{}{}{}", word(0), word(10u128.pow(21)), word(1));
        assert!(decode_reserves(&zero).is_err());
    }
}
