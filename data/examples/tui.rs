use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use glitch_core::MarketEvent;
use glitch_data::{ConnectorConfig, Exchange, Polymarket};
use glitch_data_polymarket::rest::GammaClient;
use glitch_data_polymarket::types::EventQuery;
use glitch_io::config::{load_config, AppConfig};
use glitch_viz::tui::{self, OutcomeToken, SelectableEvent, SelectableQuestion, TuiAction};
use metrics_exporter_prometheus::PrometheusBuilder;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

const CONFIG_PATH: &str = "config";

#[tokio::main]
async fn main() -> io::Result<()> {
    let config: AppConfig = load_config(Path::new(CONFIG_PATH)).expect("failed to load config");

    let port = config.visualization.prometheus_port;
    PrometheusBuilder::new()
        .with_http_listener(([0, 0, 0, 0], port))
        .install()
        .expect("failed to start Prometheus exporter");

    let (mut terminal, mut state) = tui::init()?;

    // Populate config values for display
    state.set_config_from_app(
        &config.logging.level,
        config.visualization.prometheus_port,
        &config.visualization.output_dir,
        &config.data.polymarket.tags,
        config.data.polymarket.auto_fetch_limit,
    );

    // Resolve initial asset IDs
    let mut asset_ids = resolve_asset_ids(&config).await;

    // Load available markets for the config tab
    let tags = config.data.polymarket.tags.clone();
    let limit = config.data.polymarket.auto_fetch_limit;
    match fetch_selectable_events(limit, &tags).await {
        Ok(events) => state.set_select_events(events, &asset_ids),
        Err(e) => state.set_select_error(e.to_string()),
    }

    let output_dir = PathBuf::from(&config.visualization.output_dir);

    // Start feed
    let (mut tx, mut feed_handle) = start_feed(&asset_ids, &output_dir);

    loop {
        let market_rx = tx.subscribe();
        let (_exec_tx, exec_rx) = tui::dummy_exec_channel();

        match tui::run(&mut terminal, &mut state, market_rx, exec_rx).await? {
            Some(TuiAction::PlaceOrder { .. }) => {
                state.push_log(glitch_viz::tui::LogLevel::Warn, "execution not available in TUI mode — use `just bot`".into());
            }
            Some(TuiAction::SubscribeMarkets(new_ids)) => {
                // Start tracking new markets immediately
                let polymarket = Polymarket;
                let _h = polymarket.start(
                    ConnectorConfig { symbols: new_ids },
                    tx.clone(),
                );
            }
            Some(TuiAction::ConfigSaved(new_ids)) => {
                save_asset_ids_to_config(CONFIG_PATH, &new_ids);
                state.push_log(
                    glitch_viz::tui::LogLevel::Info,
                    format!("saved {} markets to config", new_ids.len() / 2),
                );

                feed_handle.abort();
                state.markets.clear();
                state.event_count = 0;
                asset_ids = new_ids;

                let (new_tx, new_handle) = start_feed(&asset_ids, &output_dir);
                tx = new_tx;
                feed_handle = new_handle;

                state.push_log(glitch_viz::tui::LogLevel::Info, "feed restarted".into());
            }
            None => break,
        }
    }

    feed_handle.abort();
    tui::teardown(terminal)?;
    Ok(())
}

fn start_feed(asset_ids: &[String], output_dir: &Path) -> (broadcast::Sender<MarketEvent>, JoinHandle<()>) {
    let (tx, _) = broadcast::channel::<MarketEvent>(4096);

    let rx_sink = tx.subscribe();
    let _sink = glitch_viz::sink::start_jsonl_sink(rx_sink, output_dir.to_path_buf());

    let mut rx_metrics = tx.subscribe();
    tokio::spawn(async move {
        loop {
            match rx_metrics.recv().await {
                Ok(event) => glitch_viz::metrics::record_event(&event),
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    let symbols = asset_ids.to_vec();
    let feed_tx = tx.clone();
    let handle = tokio::spawn(async move {
        if symbols.is_empty() { return; }
        let polymarket = Polymarket;
        let _h = polymarket.start(ConnectorConfig { symbols }, feed_tx);
        tokio::signal::ctrl_c().await.ok();
    });

    (tx, handle)
}

async fn resolve_asset_ids(config: &AppConfig) -> Vec<String> {
    if let Ok(ids) = std::env::var("POLYMARKET_ASSET_IDS") {
        let ids: Vec<String> = ids.split(',').map(|s| s.trim().into()).filter(|s: &String| !s.is_empty()).collect();
        if !ids.is_empty() { return ids; }
    }

    if !config.data.polymarket.asset_ids.is_empty() {
        return config.data.polymarket.asset_ids.clone();
    }

    let gamma = GammaClient::new();
    let mut all_ids = Vec::new();
    let mut seen = HashSet::new();
    for tag in &config.data.polymarket.tags {
        if let Ok(events) = gamma.get_events(&EventQuery {
            active: Some(true), closed: Some(false),
            order: Some("volume".into()), ascending: Some(false),
            limit: Some(config.data.polymarket.auto_fetch_limit),
            tag_slug: if tag.is_empty() { None } else { Some(tag.clone()) },
            ..Default::default()
        }).await {
            for id in events.iter().flat_map(|e| &e.markets)
                .filter(|m| m.active && !m.closed && m.enable_order_book)
                .flat_map(|m| &m.clob_token_ids)
            {
                if seen.insert(id.clone()) { all_ids.push(id.clone()); }
            }
        }
    }
    all_ids
}

async fn fetch_selectable_events(limit: u32, tags: &[String]) -> Result<Vec<SelectableEvent>, reqwest::Error> {
    let gamma = GammaClient::new();
    let mut all_events = Vec::new();
    let mut seen_ids = HashSet::new();

    for tag in tags {
        let events = gamma.get_events(&EventQuery {
            active: Some(true), closed: Some(false),
            order: Some("volume".into()), ascending: Some(false),
            limit: Some(limit),
            tag_slug: if tag.is_empty() { None } else { Some(tag.clone()) },
            ..Default::default()
        }).await?;

        for event in events {
            if seen_ids.insert(event.id.clone()) { all_events.push(event); }
        }
    }

    Ok(all_events.into_iter()
        .filter(|e| !e.markets.is_empty())
        .map(|event| {
            let questions: Vec<SelectableQuestion> = event.markets.iter()
                .filter(|m| m.active && !m.closed && m.enable_order_book && !m.clob_token_ids.is_empty())
                .map(|m| {
                    let outcomes: Vec<OutcomeToken> = m.clob_token_ids.iter().enumerate()
                        .map(|(i, tid)| OutcomeToken {
                            label: m.outcomes.get(i).cloned().unwrap_or_else(|| format!("Outcome {}", i + 1)),
                            token_id: tid.clone(),
                        }).collect();
                    SelectableQuestion { question: m.question.clone(), outcomes, selected: false }
                }).collect();
            let single = questions.len() == 1;
            SelectableEvent { title: event.title, questions, expanded: single }
        })
        .filter(|e| !e.questions.is_empty())
        .collect())
}

fn save_asset_ids_to_config(config_dir: &str, asset_ids: &[String]) {
    let base_path = Path::new(config_dir).join("base.toml");
    let content = match std::fs::read_to_string(&base_path) { Ok(c) => c, Err(_) => return };
    let mut doc: toml::Value = match content.parse() { Ok(v) => v, Err(_) => return };

    if let Some(data) = doc.get_mut("data") {
        if let Some(poly) = data.get_mut("polymarket") {
            if let Some(tbl) = poly.as_table_mut() {
                let arr: Vec<toml::Value> = asset_ids.iter().map(|id| toml::Value::String(id.clone())).collect();
                tbl.insert("asset_ids".into(), toml::Value::Array(arr));
            }
        }
    }

    if let Ok(output) = toml::to_string_pretty(&doc) {
        let _ = std::fs::write(&base_path, output);
    }
}
