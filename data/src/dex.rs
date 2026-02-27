use glitch_core::{Chain, MarketEvent};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use crate::error::DataError;

pub struct TokenInfo {
    pub address: String,
    pub symbol: String,
    pub decimals: u8,
}

pub struct PoolConfig {
    pub pool_address: String,
    pub token0: TokenInfo,
    pub token1: TokenInfo,
    pub invert_price: bool,
}

pub struct DexConfig {
    pub ws_url: String,
    pub chain: Chain,
    pub pools: Vec<PoolConfig>,
}

pub trait DexConnector: Send + Sync {
    fn name(&self) -> &str;

    fn start(
        &self,
        config: DexConfig,
        tx: broadcast::Sender<MarketEvent>,
    ) -> JoinHandle<Result<(), DataError>>;
}
