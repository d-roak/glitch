use std::path::{Path, PathBuf};

use glitch_core::{Chain, MarketEvent, Venue};
use glitch_data::{Binance, ConnectorConfig, DexConfig, DexConnector, Exchange, PoolConfig, TokenInfo, UniswapV3};
use glitch_io::config::{load_config, AppConfig};
use glitch_strategy_template::{spread_monitor::SpreadMonitor, Strategy};
use glitch_utils::decimal::decimal_to_f64;
use metrics_exporter_prometheus::PrometheusBuilder;
use rust_decimal_macros::dec;
use tokio::sync::broadcast;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    // Load config from config/ directory
    let config: AppConfig = load_config(Path::new("config"))
        .expect("failed to load config");

    // Init tracing from config
    let filter = format!("glitch={}", config.logging.level);
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive(filter.parse().unwrap()))
        .init();

    tracing::info!(?config, "loaded config");

    // Prometheus exporter
    let port = config.visualization.prometheus_port;
    PrometheusBuilder::new()
        .with_http_listener(([0, 0, 0, 0], port))
        .install()
        .expect("failed to start Prometheus exporter");
    tracing::info!(port, "Prometheus metrics started");

    let (tx, _) = broadcast::channel::<MarketEvent>(4096);

    // JSONL sink
    let rx_sink = tx.subscribe();
    let sink_handle = glitch_viz::sink::start_jsonl_sink(
        rx_sink,
        PathBuf::from(&config.visualization.output_dir),
    );

    // Metrics recorder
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

    // Start Binance connector from config
    let binance = Binance;
    let _binance_handle = binance.start(
        ConnectorConfig {
            symbols: config.data.binance.symbols.clone(),
        },
        tx.clone(),
    );
    tracing::info!(symbols = ?config.data.binance.symbols, "Binance connector started");

    // Start Uniswap V3 connector from config (if enabled + ETH_WS_URL set)
    if config.data.uniswap.enabled {
        if let Ok(ws_url) = std::env::var("ETH_WS_URL") {
            let chain = match config.data.uniswap.chain.as_str() {
                "ethereum" => Chain::Ethereum,
                other => {
                    tracing::warn!(chain = other, "unknown chain, defaulting to Ethereum");
                    Chain::Ethereum
                }
            };

            let pools: Vec<PoolConfig> = config
                .data
                .uniswap
                .pools
                .iter()
                .map(|p| PoolConfig {
                    pool_address: p.address.clone(),
                    token0: TokenInfo {
                        address: p.token0_address.clone(),
                        symbol: p.token0_symbol.clone(),
                        decimals: p.token0_decimals,
                    },
                    token1: TokenInfo {
                        address: p.token1_address.clone(),
                        symbol: p.token1_symbol.clone(),
                        decimals: p.token1_decimals,
                    },
                    invert_price: p.invert_price,
                })
                .collect();

            let uniswap = UniswapV3;
            let _uniswap_handle = uniswap.start(
                DexConfig { ws_url, chain, pools },
                tx.clone(),
            );
            tracing::info!("Uniswap V3 connector started");
        } else {
            tracing::info!("Uniswap enabled but ETH_WS_URL not set, skipping");
        }
    }

    // Strategy: SpreadMonitor on first Binance symbol
    let symbol_str = config
        .data
        .binance
        .symbols
        .first()
        .map(|s| s.to_uppercase())
        .unwrap_or_else(|| "BTCUSDT".into());
    // Convert e.g. "BTCUSDT" → "BTC/USDT" (assumes quote is USDT)
    let display_symbol = if symbol_str.ends_with("USDT") {
        format!("{}/USDT", &symbol_str[..symbol_str.len() - 4])
    } else {
        symbol_str.clone()
    };

    let mut strategy = SpreadMonitor::new(Venue::Binance, &display_symbol, 20, dec!(2));
    tracing::info!(symbol = %display_symbol, "SpreadMonitor strategy active");

    // Main event loop — run strategy on events
    let mut rx_strategy = tx.subscribe();
    loop {
        match rx_strategy.recv().await {
            Ok(event) => {
                // Print event
                match &event {
                    MarketEvent::QuoteUpdate(q) => {
                        tracing::info!(
                            venue = %q.venue,
                            symbol = %q.symbol,
                            bid = %q.bid_price,
                            ask = %q.ask_price,
                            "quote"
                        );
                    }
                    MarketEvent::Trade(t) => {
                        tracing::info!(
                            venue = %t.venue,
                            symbol = %t.symbol,
                            price = %t.price,
                            qty = %t.qty,
                            "trade"
                        );
                    }
                }

                // Run strategy
                if let Some(signal) = strategy.on_event(&event) {
                    tracing::warn!(
                        strategy = strategy.name(),
                        signal = %signal.name,
                        symbol = %signal.symbol,
                        value = %signal.value,
                        "SIGNAL"
                    );
                    glitch_viz::signals::record_signal(
                        strategy.name(),
                        &signal.name,
                        &signal.symbol,
                        decimal_to_f64(signal.value),
                    );
                }
            }
            Err(broadcast::error::RecvError::Lagged(n)) => {
                tracing::warn!(skipped = n, "strategy consumer lagged");
            }
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }

    let _ = sink_handle.await;
    let _ = metrics_handle.await;
}
