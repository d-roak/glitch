//! Offline validation and block-specific selection of EVM execution profiles.

pub mod lanes;
mod model;
mod validation;

use std::collections::{BTreeMap, btree_map::Entry};

use glitch_canon::sha256_hex;
use serde::Serialize;
use thiserror::Error;

pub use model::*;

#[derive(Debug, Error)]
pub enum ProfileError {
    #[error("invalid chain TOML: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("chain {chain_id} has no profile windows")]
    EmptyChain { chain_id: u64 },
    #[error("chain {chain_id} occurs in multiple documents")]
    DuplicateChain { chain_id: u64 },
    #[error("chain {chain_id} has overlapping windows at block {block}")]
    Overlap { chain_id: u64, block: u64 },
    #[error("invalid profile for chain {chain_id} from block {block}: {reason}")]
    Invalid {
        chain_id: u64,
        block: u64,
        reason: String,
    },
    #[error("no profiles for chain {chain_id}")]
    UnknownChain { chain_id: u64 },
    #[error("no profile for chain {chain_id} at block {block}")]
    UncoveredBlock { chain_id: u64, block: u64 },
    #[error("cannot serialize validated chain profile: {0}")]
    Encode(#[from] serde_json::Error),
}

/// Validated rules and identity, bound to the digest computed at load time.
#[derive(Debug)]
pub struct ChainProfile {
    chain_id: u64,
    rules: ProfileRules,
    hash: ProfileHash,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct ProfileHash(String);

impl ProfileHash {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl ChainProfile {
    pub fn chain_id(&self) -> u64 {
        self.chain_id
    }

    pub fn rules(&self) -> &ProfileRules {
        &self.rules
    }

    pub fn hash(&self) -> &ProfileHash {
        &self.hash
    }
}

/// A catalog is built atomically from the contents of one TOML file per chain.
/// The caller controls file discovery and I/O.
#[derive(Debug)]
pub struct ChainCatalog(BTreeMap<u64, Vec<ChainProfile>>);

#[derive(Serialize)]
struct CanonicalProfile<'a> {
    schema: &'static str,
    chain_id: u64,
    rules: &'a ProfileRules,
}

impl ChainCatalog {
    pub fn from_toml<'a>(
        documents: impl IntoIterator<Item = &'a str>,
    ) -> Result<Self, ProfileError> {
        let mut chains = BTreeMap::new();
        for document in documents {
            let ChainFile {
                chain_id,
                mut profiles,
            } = toml::from_str(document)?;
            let Entry::Vacant(entry) = chains.entry(chain_id) else {
                return Err(ProfileError::DuplicateChain { chain_id });
            };
            if profiles.is_empty() {
                return Err(ProfileError::EmptyChain { chain_id });
            }

            profiles.sort_by_key(|rules| rules.valid_from_block);
            let mut validated = Vec::new();
            let mut previous_end = None;
            for mut rules in profiles {
                let block = rules.valid_from_block;
                validation::validate(chain_id, &mut rules).map_err(|reason| {
                    ProfileError::Invalid {
                        chain_id,
                        block,
                        reason,
                    }
                })?;
                if previous_end.is_some_and(|end| block <= end) {
                    return Err(ProfileError::Overlap { chain_id, block });
                }
                previous_end = Some(rules.valid_through_block);

                let bytes = serde_json::to_vec(&CanonicalProfile {
                    schema: "glitch-chain-profile-v1",
                    chain_id,
                    rules: &rules,
                })?;
                let hash = ProfileHash(sha256_hex(&bytes));
                validated.push(ChainProfile {
                    chain_id,
                    rules,
                    hash,
                });
            }
            entry.insert(validated);
        }
        Ok(Self(chains))
    }

    pub fn at(&self, chain_id: u64, block: u64) -> Result<&ChainProfile, ProfileError> {
        let profiles = self
            .0
            .get(&chain_id)
            .ok_or(ProfileError::UnknownChain { chain_id })?;
        let next = profiles.partition_point(|profile| profile.rules.valid_from_block <= block);
        next.checked_sub(1)
            .and_then(|index| profiles.get(index))
            .filter(|profile| block <= profile.rules.valid_through_block)
            .ok_or(ProfileError::UncoveredBlock { chain_id, block })
    }
}
