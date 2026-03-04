use rust_decimal::prelude::*;
use rust_decimal::Decimal;

pub fn decimal_to_f64(d: Decimal) -> f64 {
    d.to_f64().unwrap_or(0.0)
}

pub fn f64_to_decimal(v: f64) -> Option<Decimal> {
    Decimal::from_f64(v)
}
