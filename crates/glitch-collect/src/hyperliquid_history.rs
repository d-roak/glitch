//! Hyperliquid public perpetual history for offline research.

mod archive;
mod decode;
pub mod mock;

pub use archive::{Capture, CaptureError};
pub use decode::Page;

use serde::Serialize;

const MINUTE: u64 = 60_000;
pub const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
const CANDLE_LIMIT: u64 = 5_000;
const FUNDING_SLOTS: u64 = 499;
const POLL_OFFSET_MS: u64 = 5_000;
const MAX_UTC_MS: u64 = 253_402_300_799_999;

pub const MARKETS: &[&str] = &[
    "BTC",
    "ETH",
    "SOL",
    "HYPE",
    "xyz:GOLD",
    "xyz:CL",
    "xyz:XYZ100",
    "xyz:NVDA",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interval {
    Minute,
    FiveMinutes,
    FifteenMinutes,
    Hour,
    FourHours,
    Day,
}

impl Interval {
    pub const ALL: [Self; 6] = [
        Self::Minute,
        Self::FiveMinutes,
        Self::FifteenMinutes,
        Self::Hour,
        Self::FourHours,
        Self::Day,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Minute => "1m",
            Self::FiveMinutes => "5m",
            Self::FifteenMinutes => "15m",
            Self::Hour => "1h",
            Self::FourHours => "4h",
            Self::Day => "1d",
        }
    }

    pub fn step_ms(self) -> u64 {
        match self {
            Self::Minute => MINUTE,
            Self::FiveMinutes => 5 * MINUTE,
            Self::FifteenMinutes => 15 * MINUTE,
            Self::Hour => HOUR,
            Self::FourHours => 4 * HOUR,
            Self::Day => DAY,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Window {
    start_ms: u64,
    end_ms: u64,
}

impl Window {
    pub fn new(start_ms: u64, end_ms: u64) -> Result<Self, HistoryError> {
        if start_ms >= end_ms || end_ms > MAX_UTC_MS {
            return Err(HistoryError::Window);
        }
        Ok(Self { start_ms, end_ms })
    }

    pub fn start_ms(self) -> u64 {
        self.start_ms
    }

    pub fn end_ms(self) -> u64 {
        self.end_ms
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Plan {
    pub requested: Window,
    pub fetch: Option<Window>,
    #[serde(rename = "retention-limited")]
    pub retention_limited: Option<Window>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveCapability {
    Poll,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Freshness {
    pub live: LiveCapability,
    pub cadence_ms: u64,
    pub poll_offset_ms: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct Feed<'a> {
    market: &'a str,
    interval: Option<Interval>,
}

impl<'a> Feed<'a> {
    pub fn candles(market: &'a str, interval: Interval) -> Result<Self, HistoryError> {
        Self::new(market, Some(interval))
    }

    pub fn funding(market: &'a str) -> Result<Self, HistoryError> {
        Self::new(market, None)
    }

    fn new(market: &'a str, interval: Option<Interval>) -> Result<Self, HistoryError> {
        if !MARKETS.contains(&market) {
            return Err(HistoryError::Market);
        }
        Ok(Self { market, interval })
    }

    fn step_ms(self) -> u64 {
        self.interval.map_or(HOUR, Interval::step_ms)
    }

    pub fn cadence_ms(self) -> u64 {
        self.step_ms().max(15 * MINUTE)
    }

    pub fn freshness(self) -> Freshness {
        Freshness {
            live: LiveCapability::Poll,
            cadence_ms: self.cadence_ms(),
            poll_offset_ms: POLL_OFFSET_MS,
        }
    }

    /// Collect three cadences of closed observations to tolerate missed runs.
    pub fn keep_fresh_window(self, now_ms: u64) -> Result<Window, HistoryError> {
        let span = self.cadence_ms() * 3;
        let settled_through = now_ms
            .checked_sub(POLL_OFFSET_MS)
            .ok_or(HistoryError::Window)?;
        self.latest_window(settled_through, span)
    }

    pub fn latest_window(self, now_ms: u64, span_ms: u64) -> Result<Window, HistoryError> {
        let step = self.step_ms();
        let end = now_ms - now_ms % step;
        let start = end.checked_sub(span_ms).ok_or(HistoryError::Window)?;
        let window = Window::new(start, end)?;
        self.check_window(window, now_ms)?;
        Ok(window)
    }

    fn check_window(self, window: Window, now_ms: u64) -> Result<(), HistoryError> {
        let step = self.step_ms();
        if window.end_ms > now_ms
            || !window.start_ms.is_multiple_of(step)
            || !window.end_ms.is_multiple_of(step)
        {
            return Err(HistoryError::Window);
        }
        Ok(())
    }

    pub fn plan(self, requested: Window, now_ms: u64) -> Result<Plan, HistoryError> {
        self.check_window(requested, now_ms)?;
        let step = self.step_ms();
        let retention_start = match self.interval {
            Some(_) => (now_ms / step).saturating_sub(CANDLE_LIMIT - 1) * step,
            None => 0,
        };
        let split = retention_start.clamp(requested.start_ms, requested.end_ms);
        Ok(Plan {
            requested,
            fetch: Window::new(split, requested.end_ms).ok(),
            retention_limited: Window::new(requested.start_ms, split).ok(),
        })
    }

    pub fn decode(
        self,
        window: Window,
        received_ms: u64,
        raw: &[u8],
        expected_sha256: &str,
    ) -> Result<Page, HistoryError> {
        self.check_window(window, received_ms)?;
        if glitch_canon::sha256_hex(raw) != expected_sha256 {
            return Err(HistoryError::Checksum);
        }
        decode::page(self, window, received_ms, raw)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HistoryError {
    #[error("market is outside the declared Hyperliquid perpetual census")]
    Market,
    #[error("invalid history window or interval alignment")]
    Window,
    #[error("raw response SHA-256 mismatch")]
    Checksum,
    #[error("invalid or incomplete response coverage")]
    Coverage,
    #[error("malformed history row {index}")]
    Row { index: usize },
    #[error("series quality quarantine: {0:?}")]
    Quarantine(glitch_data::archived_series::Quarantine),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}
