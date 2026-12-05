//! Wire types for source manifests. Collection and staleness checks belong to the caller.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LegacyManifest {
    pub code_sha256: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodeManifest {
    pub schema_version: u32,
    pub dirty: bool,
    pub toolchain: String,
    /// Repository-relative paths to Rust/Python sources, manifests and the Cargo lockfile.
    pub files: BTreeMap<String, String>,
}
