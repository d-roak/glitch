use serde_json::Value;

use super::Error;

const BATCH_COLUMNS: &[&str] = &[
    "Market",
    "Net %",
    "Stress %",
    "DD %",
    "Stress DD %",
    "Trades",
    "Win %",
    "Win lower %",
    "PF",
    "Base blocks",
    "Stress blocks",
    "Pass",
];
const REPLICATION_COLUMNS: &[&str] = &[
    "Market",
    "Candidate",
    "Base %",
    "Stress %",
    "Delay %",
    "Trades",
    "Status",
];
const INTERNET_COLUMNS: &[&str] = &["Study", "Intended comparisons", "Outcome"];

pub(super) fn check(path: &str, bytes: &[u8]) -> Result<Option<(&'static str, u64)>, Error> {
    let (label, expected, actual) = match path {
        "docs/experiments/strategy-batch-001-ledger.md" => (
            "strategy_batch_comparisons",
            140,
            table_count(path, bytes, BATCH_COLUMNS, None)?,
        ),
        "docs/experiments/replication-001-ledger.md" => (
            "replication_comparisons",
            42,
            table_count(path, bytes, REPLICATION_COLUMNS, None)?,
        ),
        "docs/experiments/internet-research-001.md" => (
            "internet_research_comparisons",
            47,
            table_count(path, bytes, INTERNET_COLUMNS, Some(1))?,
        ),
        "docs/experiments/ibs-001-results.json" => (
            "ibs_daily_pairs",
            198,
            json_count(path, bytes, "/base/statistics/trades")?,
        ),
        "docs/experiments/ticks-001-results.json" => (
            "tick_records",
            328_156,
            json_count(path, bytes, "/quality/records")?,
        ),
        _ => return Ok(None),
    };
    if actual != expected {
        return Err(Error::Invalid(format!(
            "{path}: {label}: expected {expected}, found {actual}"
        )));
    }
    Ok(Some((label, actual)))
}

fn json_count(path: &str, bytes: &[u8], pointer: &str) -> Result<u64, Error> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| Error::Invalid(format!("{path}: {error}")))?;
    value
        .pointer(pointer)
        .and_then(Value::as_u64)
        .ok_or_else(|| Error::Invalid(format!("{path}: {pointer}: expected an unsigned count")))
}

fn table_count(
    path: &str,
    bytes: &[u8],
    columns: &[&str],
    count_column: Option<usize>,
) -> Result<u64, Error> {
    let text =
        std::str::from_utf8(bytes).map_err(|error| Error::Invalid(format!("{path}: {error}")))?;
    let mut count = 0_u64;
    let mut lines = text.lines().enumerate().peekable();
    while let Some((index, line)) = lines.next() {
        let line = line.trim();
        if !line.starts_with('|') {
            continue;
        }
        let invalid = || {
            Error::Invalid(format!(
                "{path}:{}: invalid table header or separator",
                index + 1
            ))
        };
        if !cells(line).is_some_and(|cells| cells.eq(columns.iter().copied())) {
            return Err(invalid());
        }
        let separator = lines
            .next()
            .and_then(|(_, line)| cells(line.trim()))
            .ok_or_else(invalid)?;
        let separator = separator.collect::<Vec<_>>();
        if separator.len() != columns.len()
            || !separator.iter().all(|cell| {
                let dashes = cell.trim_matches(':');
                dashes.len() >= 3 && dashes.bytes().all(|byte| byte == b'-')
            })
        {
            return Err(invalid());
        }
        while let Some((index, row)) = lines.next_if(|(_, line)| line.trim().starts_with('|')) {
            let invalid = || Error::Invalid(format!("{path}:{}: invalid table row", index + 1));
            let row = cells(row.trim()).ok_or_else(invalid)?.collect::<Vec<_>>();
            if row.len() != columns.len() {
                return Err(invalid());
            }
            let increment = match count_column {
                Some(column) => row
                    .get(column)
                    .and_then(|cell| cell.parse().ok())
                    .ok_or_else(invalid)?,
                None => 1,
            };
            count = count.checked_add(increment).ok_or_else(invalid)?;
        }
    }
    Ok(count)
}

fn cells(line: &str) -> Option<impl Iterator<Item = &str>> {
    Some(
        line.strip_prefix('|')?
            .strip_suffix('|')?
            .split('|')
            .map(str::trim),
    )
}
