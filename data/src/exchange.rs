use glitch_core::MarketEvent;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use crate::error::DataError;

pub struct ConnectorConfig {
    pub symbols: Vec<String>,
}

pub trait Exchange: Send + Sync {
    fn name(&self) -> &str;

    fn start(
        &self,
        config: ConnectorConfig,
        tx: broadcast::Sender<MarketEvent>,
    ) -> JoinHandle<Result<(), DataError>>;
}
