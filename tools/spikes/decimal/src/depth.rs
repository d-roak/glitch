use super::{wide_context, Rounding, Wide};
use std::io::{self, BufRead};

fn buy(shares: &str, rate: &str, exponent: &str, asks: &str) -> Option<[String; 4]> {
    let mut remaining: Wide = shares.parse().ok()?;
    let rate: Wide = rate.parse().ok()?;
    let exponent: Wide = exponent.parse().ok()?;
    let fee_tick: Wide = "0.00001".parse().unwrap();
    let notional_tick: Wide = "0.000001".parse().unwrap();
    let one = Wide::from(1u32);
    let mut notional = Wide::from(0u32);
    let mut fee = Wide::from(0u32);
    let mut limit = Wide::from(0u32);
    let mut ctx = wide_context(60, Rounding::HalfEven);
    let mut ceiling = wide_context(60, Rounding::Ceiling);

    for level in asks.split(',') {
        let (price, size) = level.split_once(':')?;
        let price: Wide = price.parse().ok()?;
        let size: Wide = size.parse().ok()?;
        let quantity = if remaining <= size { remaining } else { size };

        let mut cost = quantity;
        ctx.mul(&mut cost, &price);
        ceiling.quantize(&mut cost, &notional_tick);
        ctx.add(&mut notional, &cost);

        let mut factor = one;
        ctx.sub(&mut factor, &price);
        ctx.mul(&mut factor, &price);
        ctx.pow(&mut factor, &exponent);
        let mut level_fee = quantity;
        ctx.mul(&mut level_fee, &rate);
        ctx.mul(&mut level_fee, &factor);
        ceiling.quantize(&mut level_fee, &fee_tick);
        ctx.add(&mut fee, &level_fee);

        limit = price;
        ctx.sub(&mut remaining, &quantity);
        if remaining.is_zero() {
            break;
        }
    }

    if !remaining.is_zero() {
        return None;
    }
    let mut total = notional;
    wide_context(28, Rounding::HalfEven).add(&mut total, &fee);
    Some([notional, fee, total, limit].map(|value| value.to_string()))
}

pub(super) fn compare() -> io::Result<()> {
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    for line in io::stdin().lock().lines() {
        let line = line?;
        let fields: Vec<_> = line.split('\t').collect();
        let [suite, shares, rate, exponent, asks, expected @ ..] = fields.as_slice() else {
            panic!("invalid buy fixture: {line}");
        };
        let actual = buy(shares, rate, exponent, asks);
        assert_eq!(
            actual
                .as_ref()
                .map(|parts| parts.each_ref().map(String::as_str))
                .as_ref()
                .map(|parts| parts.as_slice()),
            Some(expected),
            "buy fixture {line}"
        );
        *counts.entry((*suite).into()).or_default() += 1;
    }
    assert!(!counts.is_empty(), "expected buy fixtures");
    for (suite, count) in counts {
        println!("{suite}: {count} buy estimates matched");
    }
    Ok(())
}
