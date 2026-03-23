use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::error::IoError;

/// Load a TOML config by merging `base.toml` with an environment overlay.
///
/// The environment is read from the `GLITCH_ENV` variable (default: "dev").
/// Files are read from `config_dir/base.toml` and `config_dir/{env}.toml`.
pub fn load_config<T: DeserializeOwned>(config_dir: &Path) -> Result<T, IoError> {
    let env = std::env::var("GLITCH_ENV").unwrap_or_else(|_| "dev".into());
    load_config_with_env(config_dir, &env)
}

pub fn load_config_with_env<T: DeserializeOwned>(
    config_dir: &Path,
    env: &str,
) -> Result<T, IoError> {
    let base_path = config_dir.join("base.toml");
    if !base_path.exists() {
        return Err(IoError::NotFound(base_path.display().to_string()));
    }

    let base_str = std::fs::read_to_string(&base_path)?;
    let mut base: toml::Value = toml::from_str(&base_str)?;

    let env_path = config_dir.join(format!("{env}.toml"));
    if env_path.exists() {
        let env_str = std::fs::read_to_string(&env_path)?;
        let env_val: toml::Value = toml::from_str(&env_str)?;
        merge_toml(&mut base, env_val);
    }

    let config: T = base.try_into().map_err(IoError::Toml)?;
    Ok(config)
}

fn merge_toml(base: &mut toml::Value, overlay: toml::Value) {
    match (base, overlay) {
        (toml::Value::Table(base_tbl), toml::Value::Table(overlay_tbl)) => {
            for (key, val) in overlay_tbl {
                let entry = base_tbl.entry(key).or_insert(toml::Value::Table(Default::default()));
                merge_toml(entry, val);
            }
        }
        (base, overlay) => {
            *base = overlay;
        }
    }
}

/// Top-level application config matching the TOML layout.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub logging: LoggingConfig,
    #[serde(default)]
    pub data: DataConfig,
    #[serde(default)]
    pub execution: ExecutionConfig,
    #[serde(default)]
    pub visualization: VisualizationConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoggingConfig {
    pub level: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DataConfig {
    #[serde(default)]
    pub binance: BinanceConfig,
    #[serde(default)]
    pub polymarket: PolymarketConfig,
    #[serde(default)]
    pub uniswap: UniswapConfig,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BinanceConfig {
    #[serde(default)]
    pub symbols: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolymarketConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub asset_ids: Vec<String>,
    #[serde(default = "default_auto_fetch_limit")]
    pub auto_fetch_limit: u32,
    #[serde(default = "default_tags")]
    pub tags: Vec<String>,
}

impl Default for PolymarketConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            asset_ids: Vec::new(),
            auto_fetch_limit: 10,
            tags: default_tags(),
        }
    }
}

fn default_tags() -> Vec<String> {
    vec!["crypto".into(), "5m".into(), "15m".into(), "1h".into(), "daily".into()]
}

fn default_true() -> bool {
    true
}

fn default_auto_fetch_limit() -> u32 {
    10
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UniswapConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub chain: String,
    #[serde(default)]
    pub pools: Vec<UniswapPoolConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UniswapPoolConfig {
    pub address: String,
    pub token0_symbol: String,
    pub token0_address: String,
    pub token0_decimals: u8,
    pub token1_symbol: String,
    pub token1_address: String,
    pub token1_decimals: u8,
    #[serde(default)]
    pub invert_price: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualizationConfig {
    #[serde(default = "default_prometheus_port")]
    pub prometheus_port: u16,
    #[serde(default = "default_output_dir")]
    pub output_dir: String,
}

impl Default for VisualizationConfig {
    fn default() -> Self {
        Self {
            prometheus_port: default_prometheus_port(),
            output_dir: default_output_dir(),
        }
    }
}

fn default_prometheus_port() -> u16 {
    9000
}

fn default_output_dir() -> String {
    "data_output".into()
}

// ── Execution config ────────────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExecutionConfig {
    #[serde(default)]
    pub polymarket: PolymarketExecConfig,
}

/// Polymarket execution config.
/// Credentials (private_key, api_key, api_secret, api_passphrase) are loaded
/// from environment variables — never stored in config files.
///
/// Required env vars:
///   POLY_PRIVATE_KEY — Ethereum private key for EIP-712 signing
///   POLY_API_KEY — CLOB API key
///   POLY_API_SECRET — CLOB API secret (base64)
///   POLY_API_PASSPHRASE — CLOB API passphrase
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolymarketExecConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_poly_host")]
    pub host: String,
    #[serde(default)]
    pub funder: String,
    #[serde(default = "default_signature_type")]
    pub signature_type: u8,
}

impl Default for PolymarketExecConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: default_poly_host(),
            funder: String::new(),
            signature_type: 2,
        }
    }
}

fn default_poly_host() -> String {
    "https://clob.polymarket.com".into()
}

fn default_signature_type() -> u8 {
    2 // GnosisSafe
}
