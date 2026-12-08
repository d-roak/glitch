//! Visibility rules for a single offline research decision.

#[derive(Clone, Copy)]
pub struct ObservationTime {
    pub source_ms: u64,
    pub received_ms: Option<u64>,
    pub available_ms: u64,
}

pub enum Stream {
    Candle,
    Funding { next_open_ms: u64 },
    Book { latency_ms: u64 },
    Trade,
    Static,
}

/// Return visible row indices in event order (receipt order for book snapshots).
/// Equal timestamps retain input order.
pub fn visible_indices(times: &[ObservationTime], decision_ms: u64, stream: Stream) -> Vec<usize> {
    let mut visible: Vec<_> = times
        .iter()
        .enumerate()
        .filter_map(|(index, time)| {
            if time.source_ms > time.available_ms
                || time
                    .received_ms
                    .is_some_and(|receipt| receipt < time.source_ms || receipt > time.available_ms)
                || time.available_ms > decision_ms
            {
                return None;
            }
            let order = match stream {
                Stream::Funding { next_open_ms } if time.source_ms >= next_open_ms => return None,
                Stream::Book { latency_ms } => {
                    let receipt = time.received_ms?;
                    if receipt > decision_ms.checked_sub(latency_ms)? {
                        return None;
                    }
                    receipt
                }
                _ => time.source_ms,
            };
            Some((order, index))
        })
        .collect();
    visible.sort_unstable();
    visible.into_iter().map(|(_, index)| index).collect()
}
