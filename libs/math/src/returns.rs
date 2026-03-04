use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;

/// Simple return: (new - old) / old.
pub fn simple_return(old: Decimal, new: Decimal) -> Option<Decimal> {
    if old.is_zero() {
        return None;
    }
    Some((new - old) / old)
}

/// Log return: ln(new / old). Returns f64 because Decimal has no ln().
pub fn log_return(old: Decimal, new: Decimal) -> Option<f64> {
    if old.is_zero() {
        return None;
    }
    let ratio = (new / old).to_f64()?;
    if ratio <= 0.0 {
        return None;
    }
    Some(ratio.ln())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn simple_return_basic() {
        assert_eq!(simple_return(dec!(100), dec!(110)), Some(dec!(0.1)));
        assert_eq!(simple_return(dec!(100), dec!(90)), Some(dec!(-0.1)));
    }

    #[test]
    fn simple_return_zero_division() {
        assert_eq!(simple_return(dec!(0), dec!(100)), None);
    }

    #[test]
    fn log_return_basic() {
        let lr = log_return(dec!(100), dec!(110)).unwrap();
        assert!((lr - (1.1_f64).ln()).abs() < 1e-10);
    }

    #[test]
    fn log_return_zero_division() {
        assert_eq!(log_return(dec!(0), dec!(100)), None);
    }
}
