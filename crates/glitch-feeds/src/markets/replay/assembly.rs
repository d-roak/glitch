//! Combine bounded collector outputs without collecting or inventing observations.

use std::{collections::BTreeMap, fs::File, io::Read, path::Path};

use super::{
    CONTRACT, Capture, MAX_BYTES, MAX_SNAPSHOTS, Mode, OFlags, Replay, Result, SECOND_CONTRACT,
    SecondaryCapture, Snapshot, open,
};

const MAX_BATCHES: usize = 1024;
const MAX_INPUT_BYTES: u64 = 2 * MAX_BYTES;

pub(crate) fn assemble(
    paths: impl IntoIterator<Item = impl AsRef<Path>>,
    now: i64,
) -> Result<Vec<u8>> {
    let batches = paths.into_iter().map(|path| {
        let file = File::from(
            open(
                path.as_ref(),
                OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOFOLLOW,
                Mode::empty(),
            )
            .map_err(|_| "cannot open pool capture batch")?,
        );
        if !file.metadata()?.is_file() {
            return Err("pool capture batch must be a regular file".into());
        }
        Ok(file)
    });
    assemble_batches(batches, now)
}

fn assemble_batches(
    batches: impl IntoIterator<Item = Result<impl Read>>,
    now: i64,
) -> Result<Vec<u8>> {
    let mut primary = BTreeMap::new();
    let mut secondary = BTreeMap::new();
    let mut remaining = MAX_INPUT_BYTES;

    for (index, batch) in batches.into_iter().enumerate() {
        if index >= MAX_BATCHES {
            return Err("too many pool capture batches".into());
        }
        let limit = remaining.min(MAX_BYTES);
        let mut bytes = Vec::new();
        batch?.take(limit + 1).read_to_end(&mut bytes)?;
        let size = bytes.len() as u64;
        if size > limit {
            return Err("pool capture input exceeds size limit".into());
        }
        remaining -= size;

        let batch: Capture =
            serde_json::from_slice(&bytes).map_err(|_| "invalid pool capture batch")?;
        if batch.chain_id != 1 || !batch.contract.eq_ignore_ascii_case(CONTRACT) {
            return Err("invalid primary pool capture identity".into());
        }
        if let Some(other) = batch.secondary {
            if !other.contract.eq_ignore_ascii_case(SECOND_CONTRACT) {
                return Err("invalid secondary pool capture identity".into());
            }
            if !batch
                .snapshots
                .iter()
                .map(|row| row.block_number)
                .eq(other.snapshots.iter().map(|row| row.block_number))
            {
                return Err(
                    "secondary pool batch must cover the same blocks as the primary".into(),
                );
            }
            insert(&mut secondary, other.snapshots)?;
        }
        insert(&mut primary, batch.snapshots)?;
    }

    if primary.is_empty() {
        return Err("expected at least one pool capture batch".into());
    }
    let secondary = if secondary.is_empty() {
        None
    } else {
        Some(SecondaryCapture {
            contract: SECOND_CONTRACT.into(),
            snapshots: linked_history(secondary)?,
        })
    };
    let capture = Capture {
        chain_id: 1,
        contract: CONTRACT.into(),
        snapshots: linked_history(primary)?,
        secondary,
    };
    let bytes = serde_json::to_vec(&capture)?;
    if bytes.len() as u64 >= MAX_BYTES {
        return Err("assembled pool capture exceeds 8 MiB with trailing newline".into());
    }
    Replay::parse(&bytes, now).map_err(|_| "assembled pool capture failed replay validation")?;
    Ok(bytes)
}

fn insert(history: &mut BTreeMap<u64, Snapshot>, snapshots: Vec<Snapshot>) -> Result<()> {
    if snapshots.is_empty()
        || snapshots
            .windows(2)
            .any(|pair| matches!(pair, [left, right] if left.block_number >= right.block_number))
    {
        return Err("empty or unordered pool capture batch".into());
    }
    for snapshot in snapshots {
        match history.entry(snapshot.block_number) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(snapshot);
            }
            std::collections::btree_map::Entry::Occupied(slot) if slot.get() == &snapshot => {}
            std::collections::btree_map::Entry::Occupied(_) => {
                return Err("conflicting overlapping pool observations".into());
            }
        }
        if history.len() > MAX_SNAPSHOTS {
            return Err("too many assembled pool observations".into());
        }
    }
    Ok(())
}

fn linked_history(history: BTreeMap<u64, Snapshot>) -> Result<Vec<Snapshot>> {
    let snapshots = history.into_values().collect::<Vec<_>>();
    for pair in snapshots.windows(2) {
        if let [left, right] = pair
            && left.block_number.checked_add(1) == Some(right.block_number)
            && let Some(parent) = &right.parent_hash
            && !parent.eq_ignore_ascii_case(&left.block_hash)
        {
            return Err("conflicting parent hash across pool observations".into());
        }
    }
    Ok(snapshots)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::markets::replay::tests::{START, candle_capture, capture, set_field};

    fn combine(batches: Vec<Value>, now: i64) -> Result<Vec<u8>> {
        assemble_batches(
            batches
                .into_iter()
                .map(|batch| Ok(std::io::Cursor::new(serde_json::to_vec(&batch)?))),
            now,
        )
    }

    #[test]
    fn reversed_overlapping_batches_supply_a_covered_candle() -> Result<()> {
        let mut rows = candle_capture()?;
        let overlap = rows.len() / 2;
        let second = rows.split_off(overlap);
        rows.push(second.first().ok_or("missing overlap")?.clone());
        let now = second
            .last()
            .and_then(|row| row.get("block_timestamp_ms"))
            .and_then(Value::as_i64)
            .ok_or("missing fixture time")?;
        let assembled = combine(vec![capture(second), capture(rows)], now)?;
        let replay = Replay::parse(&assembled, now)?;
        let (_, candles) = replay.route(
            "/api/markets/ETH-USDC/venues/captured-pool/candles",
            "interval=5m",
            now,
        )?;
        assert_eq!(
            candles
                .get("candles")
                .and_then(Value::as_array)
                .and_then(|rows| rows.last())
                .and_then(|row| row.get("volume")),
            Some(&json!("2.500000000000000000"))
        );
        Ok(())
    }

    #[test]
    fn primary_only_batches_do_not_extend_secondary_coverage() -> Result<()> {
        let rows = candle_capture()?;
        let [first, second, ..] = rows.as_slice() else {
            return Err("expected two fixture blocks".into());
        };
        let single = capture(vec![second.clone()]);
        let mut dual = capture(vec![first.clone()]);
        set_field(
            &mut dual,
            "secondary",
            json!({"contract": SECOND_CONTRACT, "snapshots": [first]}),
        )?;
        let now = START;
        let result: Value = serde_json::from_slice(&combine(vec![single, dual.clone()], now)?)?;
        assert_eq!(result.get("snapshots"), Some(&json!([first, second])));
        assert_eq!(
            result.pointer("/secondary/snapshots"),
            Some(&json!([first]))
        );

        set_field(
            &mut dual,
            "secondary",
            json!({"contract": SECOND_CONTRACT, "snapshots": [second]}),
        )?;
        assert!(combine(vec![dual], now).is_err());
        Ok(())
    }

    #[test]
    fn rejects_conflicts_and_preserves_gaps() -> Result<()> {
        let rows = candle_capture()?;
        let [first, second, third, ..] = rows.as_slice() else {
            return Err("expected three fixture blocks".into());
        };
        let now = START + 600_000;
        let mut conflicting = first.clone();
        set_field(&mut conflicting, "swap_logs", json!([]))?;
        assert!(
            combine(
                vec![capture(vec![first.clone()]), capture(vec![conflicting])],
                now
            )
            .is_err()
        );
        let mut wrong_parent = second.clone();
        set_field(
            &mut wrong_parent,
            "parent_hash",
            json!(format!("0x{:064x}", 123)),
        )?;
        assert!(
            combine(
                vec![capture(vec![first.clone()]), capture(vec![wrong_parent])],
                now
            )
            .is_err()
        );

        let bytes = combine(
            vec![capture(vec![first.clone()]), capture(vec![third.clone()])],
            now,
        )?;
        let result: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(result.get("snapshots"), Some(&json!([first, third])));
        Ok(())
    }
}
