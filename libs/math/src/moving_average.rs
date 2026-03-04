use std::collections::VecDeque;

use rust_decimal::Decimal;

/// Simple Moving Average over a fixed window.
pub struct Sma {
    period: usize,
    buffer: VecDeque<Decimal>,
    sum: Decimal,
}

impl Sma {
    pub fn new(period: usize) -> Self {
        assert!(period > 0, "SMA period must be > 0");
        Self {
            period,
            buffer: VecDeque::with_capacity(period),
            sum: Decimal::ZERO,
        }
    }

    pub fn push(&mut self, value: Decimal) {
        if self.buffer.len() == self.period {
            self.sum -= self.buffer.pop_front().unwrap();
        }
        self.sum += value;
        self.buffer.push_back(value);
    }

    pub fn value(&self) -> Option<Decimal> {
        if self.is_ready() {
            Some(self.sum / Decimal::from(self.period))
        } else {
            None
        }
    }

    pub fn is_ready(&self) -> bool {
        self.buffer.len() == self.period
    }
}

/// Exponential Moving Average with alpha = 2 / (period + 1).
pub struct Ema {
    alpha: Decimal,
    one_minus_alpha: Decimal,
    current: Option<Decimal>,
}

impl Ema {
    pub fn new(period: usize) -> Self {
        assert!(period > 0, "EMA period must be > 0");
        let two = Decimal::from(2);
        let divisor = Decimal::from(period + 1);
        let alpha = two / divisor;
        Self {
            alpha,
            one_minus_alpha: Decimal::ONE - alpha,
            current: None,
        }
    }

    pub fn push(&mut self, value: Decimal) {
        self.current = Some(match self.current {
            None => value,
            Some(prev) => self.alpha * value + self.one_minus_alpha * prev,
        });
    }

    pub fn value(&self) -> Option<Decimal> {
        self.current
    }

    pub fn is_ready(&self) -> bool {
        self.current.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn sma_window_math() {
        let mut sma = Sma::new(3);
        sma.push(dec!(10));
        sma.push(dec!(20));
        assert!(!sma.is_ready());
        assert_eq!(sma.value(), None);

        sma.push(dec!(30));
        assert!(sma.is_ready());
        assert_eq!(sma.value(), Some(dec!(20))); // (10+20+30)/3

        sma.push(dec!(40));
        assert_eq!(sma.value(), Some(dec!(30))); // (20+30+40)/3
    }

    #[test]
    fn ema_convergence() {
        let mut ema = Ema::new(10);
        // Push the same value repeatedly — EMA should converge to it
        for _ in 0..100 {
            ema.push(dec!(50));
        }
        assert_eq!(ema.value(), Some(dec!(50)));
    }

    #[test]
    fn ema_period_one_tracks_latest() {
        let mut ema = Ema::new(1);
        ema.push(dec!(10));
        assert_eq!(ema.value(), Some(dec!(10)));
        ema.push(dec!(99));
        assert_eq!(ema.value(), Some(dec!(99)));
    }
}
