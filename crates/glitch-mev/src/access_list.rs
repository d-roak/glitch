//! Offline access-list selection from guaranteed first-touch evidence.

use std::collections::{BTreeMap, BTreeSet};

use glitch_chain::{ChainProfile, FeeMarket, StorageUnit, lanes::Address};

use crate::Reject;

/// Evidence must cover every path, including early exits and reverts.
/// Count only savings that survive the path's call-frame rollbacks.
#[derive(Debug, Default)]
pub struct GuaranteedTouches {
    /// Every path pays a cold account access without an access list.
    pub cold_account: bool,
    /// Storage reads that are cold without the list on every path.
    /// Slots are unsigned, 32-byte big-endian keys.
    pub cold_reads: BTreeSet<[u8; 32]>,
}

/// Return sorted addresses and their encoded storage keys for the type-2
/// call envelope supported by the gas evaluator. Each address entry must pay
/// for itself including its intrinsic address charge.
pub fn plan(
    profile: &ChainProfile,
    touches: &BTreeMap<Address, GuaranteedTouches>,
) -> Result<BTreeMap<Address, Vec<[u8; 32]>>, Reject> {
    let rules = profile.rules();
    // Same envelope rule as the evaluator: an empty plan here would read as
    // "no list pays" when the chain cannot carry a type-2 list at all.
    if !matches!(rules.fee_market, FeeMarket::BaseFee { .. }) || !rules.tx_types.contains(&2) {
        return Err(Reject::UnsupportedEnvelope);
    }

    let schedule = &rules.gas_schedule;
    let key_saving = schedule.access_list_saving_key();
    let mut list = BTreeMap::new();
    for (&address, evidence) in touches {
        let address_saving = if evidence.cold_account {
            schedule.access_list_saving_account()
        } else {
            -i64::from(schedule.access_list_address)
        };
        let mut keys = Vec::new();
        if key_saving > 0 {
            let mut last_page = None;
            for &key in &evidence.cold_reads {
                if let StorageUnit::Page { slots } = schedule.storage_unit {
                    let mut page_start = key;
                    // Validated page widths are powers of two that fit in u16.
                    let low = u16::from_be_bytes([key[30], key[31]]);
                    page_start[30..].copy_from_slice(&(low & !(slots - 1)).to_be_bytes());
                    if last_page == Some(page_start) {
                        continue;
                    }
                    last_page = Some(page_start);
                }
                keys.push(key);
            }
        }

        let net_saving = i128::from(address_saving) + i128::from(key_saving) * keys.len() as i128;
        if net_saving > 0 {
            list.insert(address, keys);
        }
    }
    Ok(list)
}
