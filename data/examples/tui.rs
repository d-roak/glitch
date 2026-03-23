use std::io;
use std::path::{Path, PathBuf};

use glitch_core::MarketEvent;
use glitch_data::{ConnectorConfig, Exchange, Polymarket};
use glitch_data_polymarket::rest::GammaClient;
use glitch_data_polymarket::types::EventQuery;
use glitch_io::config::{load_config, AppConfig};
use glitch_viz::tui::{self, SelectableMarket, TuiAction};
use metrics_exporter_prometheus::PrometheusBuilder;
use tokio::sync::broadcast;

#[tokio::main]
async fn main() -> io::Result<()> {
    let config: AppConfig = load_config(Path::new("config")).expect("failed to load config");

    let port = config.visualization.prometheus_port;
    PrometheusBuilder::new()
        .with_http_listener(([0, 0, 0, 0], port))
        .install()
        .expect("failed to start Prometheus exporter");

    let (mut terminal, mut state) = tui::init()?;

    // Check for pre-configured asset IDs (env var or config)
    let preconfigured = resolve_preconfigured(&config);

    let asset_ids = if !preconfigured.is_empty() {
        // Skip selection, go straight to feed
        preconfigured
    } else {
        // Fetch markets and show selector
        match fetch_selectable_markets(config.data.polymarket.auto_fetch_limit).await {
            Ok(markets) => state.set_available_markets(markets),
            Err(e) => state.set_select_error(e.to_string()),
        }

        match tui::run_select(&mut terminal, &mut state)? {
            TuiAction::StartFeed(ids) => ids,
            TuiAction::Quit => {
                tui::teardown(terminal)?;
                return Ok(());
            }
        }
    };

    if asset_ids.is_empty() {
        tui::teardown(terminal)?;
        eprintln!("no markets selected");
        return Ok(());
    }

    // Start infrastructure
    let (tx, _) = broadcast::channel::<MarketEvent>(4096);

    let rx_sink = tx.subscribe();
    let _sink = glitch_viz::sink::start_jsonl_sink(
        rx_sink,
        PathBuf::from(&config.visualization.output_dir),
    );

    let mut rx_metrics = tx.subscribe();
    let _metrics = tokio::spawn(async move {
        loop {
            match rx_metrics.recv().await {
                Ok(event) => glitch_viz::metrics::record_event(&event),
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    // Start Polymarket WebSocket feed
    let polymarket = Polymarket;
    let _handle = polymarket.start(
        ConnectorConfig { symbols: asset_ids },
        tx.clone(),
    );

    // Run execution monitoring TUI
    let market_rx = tx.subscribe();
    let (_exec_tx, exec_rx) = tui::dummy_exec_channel();

    tui::run_feed_loop(&mut terminal, &mut state, market_rx, exec_rx).await?;

    tui::teardown(terminal)?;
    Ok(())
}

fn resolve_preconfigured(config: &AppConfig) -> Vec<String> {
    if let Ok(ids) = std::env::var("POLYMARKET_ASSET_IDS") {
        let ids: Vec<String> = ids.split(',')
            .map(|s| s.trim().into())
            .filter(|s: &String| !s.is_empty())
            .collect();
        if !ids.is_empty() {
            return ids;
        }
    }

    config.data.polymarket.asset_ids.clone()
}

async fn fetch_selectable_markets(limit: u32) -> Result<Vec<SelectableMarket>, reqwest::Error> {
    let gamma = GammaClient::new();
    let events = gamma
        .get_events(&EventQuery {
            active: Some(true),
            closed: Some(false),
            order: Some("volume".into()),
            ascending: Some(false),
            limit: Some(limit),
            ..Default::default()
        })
        .await?;

    let markets: Vec<SelectableMarket> = events
        .iter()
        .flat_map(|event| {
            event
                .markets
                .iter()
                .filter(|m| m.active && !m.closed && m.enable_order_book && !m.clob_token_ids.is_empty())
                .map(|m| SelectableMarket {
                    event_title: event.title.clone(),
                    question: m.question.clone(),
                    token_ids: m.clob_token_ids.clone(),
                    selected: false,
                })
        })
        .collect();

    Ok(markets)
}
