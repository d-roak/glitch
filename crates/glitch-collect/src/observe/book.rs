use std::{cmp::Ordering, fmt};

use glitch_canon::{DecimalString, Strict, Value};
use glitch_num::{Dec, py_context::PyContext};

const MAX_BOOK_AGE_MS: u64 = 30_000;
const MAX_FUTURE_SKEW_MS: u64 = 2_000;

/// Rejection reason for a public order-book component.
#[derive(Debug)]
pub struct BookError(String);

impl fmt::Display for BookError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for BookError {}

fn reject(message: impl Into<String>) -> BookError {
    BookError(message.into())
}

/// Decode and validate a public L2 response against the exact market and receipt time.
///
/// Returns the legacy book component payload (raw response and spread in basis
/// points), suitable for encoding with `PyJson::legacy`. The caller supplies
/// the receipt timestamp in epoch milliseconds and owns transport and persistence.
pub fn validate_book(response: &[u8], coin: &str, received_ms: u64) -> Result<Value, BookError> {
    let raw = Strict::value(response).map_err(|error| reject(error.to_string()))?;
    let [symbol, time, levels] = fields(&raw, ["coin", "time", "levels"])?;
    if !matches!(symbol, Value::String(symbol) if symbol == coin) {
        return Err(reject("L2 book symbol differs from exact declared market"));
    }
    let source_ms = nonnegative(time, "book time")?;
    if received_ms.saturating_sub(source_ms) > MAX_BOOK_AGE_MS
        || source_ms.saturating_sub(received_ms) > MAX_FUTURE_SKEW_MS
    {
        return Err(reject("L2 book is stale or future-dated"));
    }
    let [bids, asks] = array(levels)? else {
        return Err(reject("L2 book requires bid and ask sides"));
    };
    let zero = Dec::parse("0").map_err(arithmetic)?;
    let bid = best_price(bids, Ordering::Greater, &zero)?;
    let ask = best_price(asks, Ordering::Less, &zero)?;
    if bid.compare(&ask) != Ordering::Less {
        return Err(reject("L2 book is crossed or locked"));
    }
    let spread = spread_bps(&bid, &ask, &zero).map_err(arithmetic)?;
    Ok(Value::Object(vec![
        ("raw".to_owned(), raw),
        ("spread_bps".to_owned(), Value::String(spread)),
    ]))
}

fn fields<'a, const N: usize>(
    value: &'a Value,
    keys: [&str; N],
) -> Result<[&'a Value; N], BookError> {
    let invalid = || {
        reject(format!(
            "Expected object with exactly these fields: {}",
            keys.join(" ")
        ))
    };
    let Value::Object(entries) = value else {
        return Err(invalid());
    };
    if entries.len() != N {
        return Err(invalid());
    }
    let mut values = [value; N];
    for (slot, key) in values.iter_mut().zip(keys) {
        *slot = entries
            .iter()
            .find_map(|(name, value)| (name == key).then_some(value))
            .ok_or_else(invalid)?;
    }
    Ok(values)
}

fn array(value: &Value) -> Result<&[Value], BookError> {
    match value {
        Value::Array(values) => Ok(values),
        _ => Err(reject("Expected JSON array")),
    }
}

fn nonnegative(value: &Value, name: &str) -> Result<u64, BookError> {
    match value {
        Value::Integer(number) if *number >= 0 => Ok(number.unsigned_abs()),
        _ => Err(reject(format!("{name} must be a nonnegative integer"))),
    }
}

fn decimal(value: &Value, name: &str) -> Result<Dec, BookError> {
    let Value::String(text) = value else {
        return Err(reject(format!("{name} must be a decimal string")));
    };
    let invalid = || reject(format!("{name} must be a finite decimal"));
    let wire = DecimalString::try_from(text.clone()).map_err(|_| invalid())?;
    Dec::parse(wire.as_str()).map_err(|_| invalid())
}

fn best_price(side: &Value, ordering: Ordering, zero: &Dec) -> Result<Dec, BookError> {
    let side = array(side)?;
    let [first, remaining @ ..] = side else {
        return Err(reject("L2 book requires 1 to 20 levels per side"));
    };
    if side.len() > 20 {
        return Err(reject("L2 book requires 1 to 20 levels per side"));
    }
    let best = level_price(first, zero)?;
    let mut previous = best;
    for level in remaining {
        let price = level_price(level, zero)?;
        if previous.compare(&price) != ordering {
            return Err(reject("L2 levels must be strictly sorted best price first"));
        }
        previous = price;
    }
    Ok(best)
}

fn level_price(value: &Value, zero: &Dec) -> Result<Dec, BookError> {
    let [price, size, count] = fields(value, ["px", "sz", "n"])?;
    let price = decimal(price, "px")?;
    let size = decimal(size, "sz")?;
    if price.compare(zero) != Ordering::Greater
        || size.compare(zero) != Ordering::Greater
        || nonnegative(count, "n")? == 0
    {
        return Err(reject("L2 prices, sizes and order counts must be positive"));
    }
    Ok(price)
}

fn spread_bps(bid: &Dec, ask: &Dec, zero: &Dec) -> Result<String, glitch_num::NumError> {
    let context = PyContext::default28();
    // Preserve the Python Decimal operation order, including sum's initial zero.
    let sum = context.add(&context.add(zero, bid)?, ask)?;
    let midpoint = context.div(&sum, &Dec::parse("2")?)?;
    let fraction = context.div(&context.sub(ask, bid)?, &midpoint)?;
    Ok(context
        .mul(&fraction, &Dec::parse("10000")?)?
        .to_canonical_string())
}

fn arithmetic(error: glitch_num::NumError) -> BookError {
    reject(format!("L2 spread arithmetic failed: {error}"))
}
