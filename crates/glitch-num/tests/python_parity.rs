#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

use glitch_num::{Dec, NumError, RoundingMode, py_context::PyContext};

#[test]
fn one_million_cpython_vectors() {
    let mut oracle = Command::new("python3")
        .args([
            "-I",
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors.py"),
        ])
        .stdout(Stdio::piped())
        .spawn()
        .expect("start local CPython oracle");
    let stream = BufReader::new(oracle.stdout.take().unwrap());
    let mut first_mismatch = None;
    let mut count = 0;
    for line in stream.lines() {
        let line = line.unwrap();
        count += 1;
        if first_mismatch.is_some() {
            continue;
        }
        let fields: Vec<_> = line.split('\t').collect();
        let [precision, operation, left, right, exponent, expected] = fields.as_slice() else {
            panic!("malformed oracle vector: {line}");
        };
        let ctx = PyContext::half_even(precision.parse().unwrap()).unwrap();
        let lhs = Dec::parse(left).unwrap();
        let rhs = Dec::parse(right).unwrap();
        let exponent = exponent.parse().unwrap();
        let actual = match *operation {
            "0" => ctx.add(&lhs, &rhs),
            "1" => ctx.sub(&lhs, &rhs),
            "2" => ctx.mul(&lhs, &rhs),
            "3" => ctx.div(&lhs, &rhs),
            "4" => ctx.quantize(&lhs, exponent, RoundingMode::Down),
            "5" => ctx.quantize(&lhs, exponent, RoundingMode::HalfEven),
            "6" => ctx.normalize(&lhs),
            "7" => Ok(Dec::parse(match lhs.compare(&rhs) {
                std::cmp::Ordering::Less => "-1",
                std::cmp::Ordering::Equal => "0",
                std::cmp::Ordering::Greater => "1",
            })
            .unwrap()),
            "8" => Ok(lhs),
            "9" => lhs.mul_round(&rhs, exponent, RoundingMode::HalfEven),
            "10" => lhs.div_round(&rhs, exponent, RoundingMode::HalfEven),
            _ => panic!("unknown oracle operation: {line}"),
        }
        .map_or_else(
            |error| match error {
                NumError::InvalidOperation => "error".to_owned(),
                _ => error.to_string(),
            },
            |result| result.to_canonical_string(),
        );
        if actual != *expected {
            first_mismatch = Some(format!("vector {count}: {line}, got {actual}"));
        }
    }
    assert!(oracle.wait().unwrap().success());
    assert_eq!(count, 1_000_000);
    assert_eq!(first_mismatch, None);
}
