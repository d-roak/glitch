/// Synthetic OHLC with a repeating trend and reversal for hourly replay.
/// Leave the established fixture prices for all other intervals.
pub fn prices(start_ms: u64, step_ms: u64) -> [u64; 4] {
    const HOUR_MS: u64 = 3_600_000;
    if step_ms != HOUR_MS {
        return [100, 103, 99, 102];
    }
    let hour = start_ms / HOUR_MS % 32;
    let open = 100 + hour.min(32 - hour);
    let next = (hour + 1) % 32;
    let close = 100 + next.min(32 - next);
    [open, open.max(close), open.min(close), close]
}
