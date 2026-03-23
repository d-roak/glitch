use std::path::{Path, PathBuf};

use glitch_core::MarketEvent;
use glitch_data::{ConnectorConfig, Exchange, Polymarket};
use glitch_data_polymarket::rest::{ClobReader, GammaClient};
use glitch_data_polymarket::types::EventQuery;
use glitch_io::config::{load_config, AppConfig};
use metrics_exporter_prometheus::PrometheusBuilder;
use tokio::sync::broadcast;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    let config: AppConfig = load_config(Path::new("config")).expect("failed to load config");

    let filter = format!("glitch={}", config.logging.level);
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive(filter.parse().unwrap()))
        .init();

    tracing::info!("loaded config");

    let port = config.visualization.prometheus_port;
    PrometheusBuilder::new()
        .with_http_listener(([0, 0, 0, 0], port))
        .install()
        .expect("failed to start Prometheus exporter");
    tracing::info!(port, "Prometheus metrics started");

    if !config.data.polymarket.enabled {
        tracing::info!("Polymarket disabled in config");
        return;
    }

    let (tx, _) = broadcast::channel::<MarketEvent>(4096);

    // JSONL sink
    let rx_sink = tx.subscribe();
    let _sink_handle = glitch_viz::sink::start_jsonl_sink(
        rx_sink,
        PathBuf::from(&config.visualization.output_dir),
    );

    // Metrics recorder
    let mut rx_metrics = tx.subscribe();
    let _metrics_handle = tokio::spawn(async move {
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

    // Resolve asset IDs: env var > config > auto-fetch
    let asset_ids = resolve_asset_ids(&config).await;
    if asset_ids.is_empty() {
        tracing::error!("no asset IDs to subscribe to");
        return;
    }

    for id in &asset_ids {
        tracing::info!(token_id = %id, "subscribing");
    }

    // Print orderbook snapshot for first asset
    let clob = ClobReader::new();
    if let Ok(book) = clob.get_orderbook(&asset_ids[0]).await {
        tracing::info!(
            token_id = %asset_ids[0],
            bids = book.bids.len(),
            asks = book.asks.len(),
            "orderbook snapshot"
        );
    }

    // Start Polymarket WebSocket feed
    let polymarket = Polymarket;
    let _handle = polymarket.start(ConnectorConfig { symbols: asset_ids }, tx.clone());

    // Print events to stdout
    let mut rx_print = tx.subscribe();
    tracing::info!("listening for Polymarket events...");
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
}

async fn resolve_asset_ids(config: &AppConfig) -> Vec<String> {
    // 1. Env var override
    if let Ok(ids) = std::env::var("POLYMARKET_ASSET_IDS") {
        let ids: Vec<String> = ids.split(',').map(|s| s.trim().into()).filter(|s: &String| !s.is_empty()).collect();
        if !ids.is_empty() {
            tracing::info!("using asset IDs from POLYMARKET_ASSET_IDS env var");
            return ids;
        }
    }

    // 2. Config file
    if !config.data.polymarket.asset_ids.is_empty() {
        tracing::info!("using asset IDs from config");
        return config.data.polymarket.asset_ids.clone();
    }

    // 3. Auto-fetch top markets across all configured tags
    let limit = config.data.polymarket.auto_fetch_limit;
    let tags = &config.data.polymarket.tags;
    tracing::info!(limit, ?tags, "no asset IDs configured, fetching top markets...");

    let gamma = GammaClient::new();
    let mut all_ids = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for tag in tags {
        match gamma
            .get_events(&EventQuery {
                active: Some(true),
                closed: Some(false),
                order: Some("volume".into()),
                ascending: Some(false),
                limit: Some(limit),
                tag_slug: if tag.is_empty() { None } else { Some(tag.clone()) },
                ..Default::default()
            })
            .await
        {
            Ok(events) => {
                for id in events
                    .iter()
                    .flat_map(|e| &e.markets)
                    .filter(|m| m.active && !m.closed && m.enable_order_book)
                    .flat_map(|m| &m.clob_token_ids)
                {
                    if seen.insert(id.clone()) {
                        all_ids.push(id.clone());
                    }
                }
            }
            Err(e) => {
                tracing::warn!(tag, err = %e, "failed to fetch markets for tag");
            }
        }
    }

    tracing::info!(count = all_ids.len(), "fetched markets from Gamma API");
    all_ids
}
