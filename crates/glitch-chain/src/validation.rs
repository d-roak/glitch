use crate::{
    FeeMarket, Lookback, Mempool, Ordering, ProfileRules, Reserve, SourceGroup, StorageUnit,
};

const TX_TYPES: [i64; 5] = [0, 1, 2, 3, 4];

pub(crate) fn validate(chain_id: u64, rules: &mut ProfileRules) -> Result<(), String> {
    if chain_id == 0 || rules.valid_from_block > rules.valid_through_block {
        return Err("invalid chain ID or reversed block window".into());
    }
    if rules.timing.block_time_ms == 0 || rules.timing.finality_ms == 0 {
        return Err("block time and finality must be positive".into());
    }
    if rules.reorg.max_depth == 0 && rules.timing.finality_ms > rules.timing.block_time_ms {
        return Err("zero reorg depth requires finality within one block".into());
    }

    match rules.gas_schedule.storage_unit {
        StorageUnit::Slot {} => {}
        StorageUnit::Page { slots } if slots > 1 && slots.is_power_of_two() => {}
        StorageUnit::Page { .. } => {
            return Err("page slots must be a power of two greater than one".into());
        }
    }

    if rules.tx_types.is_empty() || rules.tx_types.iter().any(|kind| !TX_TYPES.contains(kind)) {
        return Err(format!(
            "expected a non-empty tx_types subset of {TX_TYPES:?}"
        ));
    }
    if rules.ordering.is_empty() {
        return Err("ordering must not be empty".into());
    }
    for ordering in &mut rules.ordering {
        match ordering {
            Ordering::PriorityFee {} | Ordering::Fcfs {} => {}
            Ordering::BuilderBundle { endpoints } => {
                if endpoints.is_empty() || endpoints.iter().any(|url| !is_https_url(url)) {
                    return Err("builder bundles require HTTPS endpoints".into());
                }
            }
            Ordering::OnchainAuction { handler, .. } => {
                let valid = handler.strip_prefix("0x").is_some_and(|address| {
                    address.len() == 40
                        && address.bytes().all(|byte| byte.is_ascii_hexdigit())
                        && address.bytes().any(|byte| byte != b'0')
                });
                if !valid {
                    return Err("auction handler must be a non-zero 20-byte hex address".into());
                }
                handler.make_ascii_lowercase();
            }
        }
    }

    validate_parameters(rules)?;
    for group in SourceGroup::ALL {
        let sources = rules
            .sources
            .get_mut(&group)
            .filter(|sources| !sources.is_empty())
            .ok_or_else(|| format!("missing citation for {group:?}"))?;
        if sources
            .iter()
            .any(|source| !is_https_url(&source.url) || !is_date(&source.retrieved_at))
        {
            return Err(format!(
                "invalid HTTPS citation or retrieval date for {group:?}"
            ));
        }
        sources.sort_by(|a, b| (&a.url, &a.retrieved_at).cmp(&(&b.url, &b.retrieved_at)));
        sources.dedup_by(|a, b| a.url == b.url && a.retrieved_at == b.retrieved_at);
    }
    Ok(())
}

fn validate_parameters(rules: &ProfileRules) -> Result<(), String> {
    match rules.fee_market {
        FeeMarket::Legacy {} | FeeMarket::Fixed { .. } => {}
        FeeMarket::BaseFee {
            change_denominator,
            elasticity,
        } => {
            if change_denominator == 0 || elasticity == 0 {
                return Err("base fee parameters must be positive".into());
            }
        }
    }
    match rules.mempool {
        Mempool::PublicGossip {} | Mempool::SequencerPrivate {} | Mempool::None {} => {}
        Mempool::LeaderForwarded { lookahead_leaders } => {
            if lookahead_leaders == 0 {
                return Err("leader-forwarded mempool requires a positive lookahead".into());
            }
        }
    }
    if rules
        .replacement
        .as_ref()
        .is_some_and(|policy| !(1..=10_000).contains(&policy.min_bump_bps))
    {
        return Err("replacement bump must be between 1 and 10000 bps".into());
    }
    match rules.reserve {
        Reserve::None {} => {}
        Reserve::MinBalance { wei, .. } => {
            if wei.0 == 0 {
                return Err("minimum balance must be positive".into());
            }
        }
    }
    match rules.state_lookback {
        Lookback::HeadOnly {} | Lookback::Archive {} => {}
        Lookback::Recent { blocks } => {
            if blocks == 0 {
                return Err("recent state lookback must be positive".into());
            }
        }
    }
    let limits = &rules.limits;
    if limits.tx_gas == 0
        || limits.tx_gas > limits.block_gas
        || limits.runtime_code == 0
        || limits.init_code == 0
        || limits.memory_cap == 0
    {
        return Err("limits must be positive and transaction gas must fit within block gas".into());
    }
    Ok(())
}

// Restrict profile URLs to HTTPS and DNS-style authorities without userinfo or ports.
fn is_https_url(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    host.contains('.')
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
        && rest
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && !b"\\<>\"".contains(&byte))
}

fn is_date(value: &str) -> bool {
    let Ok(date) = value.parse::<toml::value::Datetime>() else {
        return false;
    };
    let Some(date) = date
        .date
        .filter(|_| date.time.is_none() && date.offset.is_none())
    else {
        return false;
    };
    let leap = date.year.is_multiple_of(4)
        && (!date.year.is_multiple_of(100) || date.year.is_multiple_of(400));
    let days = match date.month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    date.year > 0 && (1..=12).contains(&date.month) && (1..=days).contains(&date.day)
}
