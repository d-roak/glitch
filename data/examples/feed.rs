use std::path::PathBuf;

use glitch_core::{Chain, MarketEvent};
use glitch_data::{Binance, ConnectorConfig, DexConfig, Exchange, PoolConfig, TokenInfo, UniswapV3};
use glitch_data::dex::DexConnector;
use metrics_exporter_prometheus::PrometheusBuilder;
use tokio::sync::broadcast;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("glitch=info".parse().unwrap()))
        .init();

    // Prometheus exporter on :9000/metrics
    PrometheusBuilder::new()
        .with_http_listener(([0, 0, 0, 0], 9000))
        .install()
        .expect("failed to start Prometheus exporter");

    tracing::info!("Prometheus metrics at http://localhost:9000/metrics");

    let (tx, _) = broadcast::channel::<MarketEvent>(4096);

    // Start JSONL sink
    let rx_sink = tx.subscribe();
    let sink_handle = glitch_viz::sink::start_jsonl_sink(rx_sink, PathBuf::from("data_output"));

    // Start metrics recorder
    let mut rx_metrics = tx.subscribe();
    let metrics_handle = tokio::spawn(async move {
        loop {
            match rx_metrics.recv().await {
                Ok(event) => glitch_viz::metrics::record_event(&event),
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    tracing::warn!(skipped = n, "metrics consumer lagged");
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    // Start Binance connector for BTC/USDT
    let binance = Binance;
    let _binance_handle = binance.start(
        ConnectorConfig {
            symbols: vec!["btcusdt".into()],
        },
        tx.clone(),
    );

    // Start Uniswap V3 connector for USDC/WETH pool (if ETH_WS_URL is set)
    if let Ok(ws_url) = std::env::var("ETH_WS_URL") {
        let uniswap = UniswapV3;
        let _uniswap_handle = uniswap.start(
            DexConfig {
                ws_url,
                chain: Chain::Ethereum,
                pools: vec![PoolConfig {
                    pool_address: "0x88e6A0c2dDD26FEEb64F039a2c41296FcB3f5640".into(),
                    token0: TokenInfo {
                        address: "0xA0b86991c6218b36c1d19D4a2e9Eb0cE3606eB48".into(),
                        symbol: "USDC".into(),
                        decimals: 6,
                    },
                    token1: TokenInfo {
                        address: "0xC02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2".into(),
                        symbol: "WETH".into(),
                        decimals: 18,
                    },
                    invert_price: true,
                }],
            },
            tx.clone(),
        );
        tracing::info!("listening for WETH/USDC swaps on Uniswap V3...");
    } else {
        tracing::info!("ETH_WS_URL not set, skipping Uniswap V3 connector");
    }

    // Print events to stdout
    let mut rx_print = tx.subscribe();
    tracing::info!("listening for events...");
    loop {
        match rx_print.recv().await {
            Ok(event) => match &event {
                MarketEvent::QuoteUpdate(q) => {
                    println!(
                        "[{}] {} {} bid={} ask={}",
                        q.venue, q.symbol, q.timestamp, q.bid_price, q.ask_price
                    );
                }
                MarketEvent::Trade(t) => {
                    println!(
                        "[{}] {} {} trade price={} qty={} buyer_maker={}",
                        t.venue, t.symbol, t.timestamp, t.price, t.qty, t.is_buyer_maker
                    );
                }
            },
            Err(broadcast::error::RecvError::Lagged(n)) => {
                tracing::warn!(skipped = n, "print consumer lagged");
            }
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }

    let _ = sink_handle.await;
    let _ = metrics_handle.await;
}
