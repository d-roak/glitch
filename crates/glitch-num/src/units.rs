use crate::{Dec, NumError, RoundingMode};

fn validate(value: Dec, positive: bool) -> Result<Dec, NumError> {
    let digits = value.0.digits();
    let adjusted = i64::from(value.0.exponent()) + i64::from(digits) - 1;
    if digits > 24
        || adjusted.abs() > 24
        || (positive && (value.0.is_negative() || value.0.is_zero()))
    {
        return Err(NumError::InvalidFinancialValue);
    }
    Ok(value)
}

macro_rules! financial_value {
    ($name:ident, $positive:expr) => {
        #[derive(Debug, Clone, Copy)]
        pub struct $name(Dec);

        impl $name {
            pub fn new(value: Dec) -> Result<Self, NumError> {
                validate(value, $positive).map(Self)
            }

            pub fn as_dec(&self) -> &Dec {
                &self.0
            }
        }
    };
}

financial_value!(Price, true);
financial_value!(Qty, true);
financial_value!(Money, false);
financial_value!(Rate, false);

macro_rules! integer_unit {
    ($name:ident, $source:ident) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct $name(i128);

        impl $name {
            pub fn from_dec_exact(value: &$source, exponent: i32) -> Result<Self, NumError> {
                let value = value.as_dec();
                // Positive financial values have adjusted exponent >= -24.
                // Finer steps cannot leave a coefficient that fits i128.
                if exponent < -62 {
                    return Err(NumError::Overflow);
                }
                let mut rounded = value.quantize(exponent, RoundingMode::Down)?;
                if rounded.compare(value).is_ne() {
                    return Err(NumError::InexactConversion);
                }
                rounded
                    .0
                    .coefficient()
                    .map(Self)
                    .map_err(|_| NumError::Overflow)
            }

            pub fn get(self) -> i128 {
                self.0
            }
        }
    };
}

integer_unit!(Lots, Qty);
integer_unit!(Ticks, Price);

/// Native perpetual symbol syntax and lot precision. Market existence must be
/// verified by the venue adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instrument {
    coin: String,
    sz_decimals: u8,
}

impl Instrument {
    pub fn new(coin: impl Into<String>, sz_decimals: u8) -> Result<Self, NumError> {
        let coin = coin.into();
        let mut bytes = coin.bytes();
        if sz_decimals > 6
            || coin.len() > 32
            || !bytes
                .next()
                .is_some_and(|byte| byte.is_ascii_alphanumeric())
            || !bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            return Err(NumError::InvalidInstrument);
        }
        Ok(Self { coin, sz_decimals })
    }

    pub fn coin(&self) -> &str {
        &self.coin
    }

    pub fn sz_decimals(&self) -> u8 {
        self.sz_decimals
    }

    pub fn lot_exponent(&self) -> i32 {
        -i32::from(self.sz_decimals)
    }
}
