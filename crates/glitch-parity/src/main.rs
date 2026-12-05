//! Test-only CLI for the harness fixture. Uses integer arithmetic independently of Decimal.

use glitch_parity::{Vector, assert_bit_exact, load_vectors};
use serde::Deserialize;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::thread;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FeeInput {
    share_cents: u128,
    price_ticks: u128,
    rate_bps: u128,
    exponent: u32,
}

fn evaluate(vector: &Vector) -> Result<String, String> {
    if vector.function != "quant.polymarket.fee_for" {
        return Err(format!(
            "{}: unknown function {}",
            vector.id, vector.function
        ));
    }
    let FeeInput {
        share_cents,
        price_ticks,
        rate_bps,
        exponent,
    } = serde_json::from_value(vector.input.clone()).map_err(|error| error.to_string())?;
    if share_cents == 0
        || share_cents > 1_000_000
        || price_ticks >= 10_000
        || rate_bps > 10_000
        || exponent > 2
    {
        return Err(format!("{}: invalid fee fixture inputs", vector.id));
    }
    let result = if price_ticks == 0 {
        serde_json::json!({"error": "invalid_price"})
    } else {
        let numerator =
            share_cents * rate_bps * (price_ticks * (10_000 - price_ticks)).pow(exponent);
        let denominator = 10 * 100_000_000_u128.pow(exponent);
        let units = numerator.div_ceil(denominator);
        serde_json::json!({"fee": format!("{}.{:05}", units / 100_000, units % 100_000)})
    };
    let actual = result.to_string();
    let expected = vector.expected.to_string();
    assert_bit_exact(actual.as_bytes(), expected.as_bytes()).map_err(|error| {
        format!(
            "{}: {error}, expected {expected}, actual {actual}",
            vector.id
        )
    })?;
    Ok(serde_json::json!({"id": vector.id, "result": result}).to_string())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [path, mode] = args.as_slice() else {
        return Err("usage: glitch-parity VECTORS serial|parallel".into());
    };
    let vectors = load_vectors(Path::new(path))?;
    let workers = match mode.to_str() {
        Some("serial") => 1,
        Some("parallel") => 4,
        _ => return Err("expected serial or parallel".into()),
    };
    let mut output = BufWriter::new(io::stdout().lock());
    thread::scope(|scope| {
        let batches: Vec<_> = vectors
            .chunks(vectors.len().div_ceil(workers))
            .map(|batch| {
                scope.spawn(move || batch.iter().map(evaluate).collect::<Result<Vec<_>, _>>())
            })
            .collect();
        for batch in batches {
            for line in batch
                .join()
                .map_err(|_| "parity fixture worker panicked")??
            {
                writeln!(output, "{line}").map_err(|error| error.to_string())?;
            }
        }
        Ok::<_, String>(())
    })?;
    output.flush()?;
    Ok(())
}
