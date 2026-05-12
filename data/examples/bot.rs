use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use chrono::{DateTime, Utc};
use glitch_aggregator::{Aggregator, BrokerMap, RoutingPolicy, SymbolMap, static_ref_prices};
use glitch_core::MarketEvent;
use glitch_data::{Binance, ConnectorConfig, Exchange, Polymarket};
use std::collections::HashMap;
use glitch_data_polymarket::rest::GammaClient;
use glitch_data_polymarket::types::{EventQuery, GammaEvent};
use glitch_execution::Broker;
use glitch_execution_polymarket::client::PolymarketBroker;
use glitch_execution_polymarket::types::{ApiCredentials, PolymarketConfig};
use glitch_execution_polymarket::ws::UserWsHandle;
use glitch_io::config::{load_config, AppConfig};
use glitch_risk::{
    AccountState, IntentKind, OrderIntent, RiskEnvelope, RiskService, SizeSpec, Tif,
};
use glitch_strategy_contrarian_close::{ContrarianClose, MarketPair, TokenSide};
use glitch_viz::tui::{self, ExecEvent, LogLevel, TuiAction};
use metrics_exporter_prometheus::PrometheusBuilder;
use rust_decimal::Decimal;
use std::sync::Arc;
use tokio::sync::{broadcast, mpsc};

const CONFIG_PATH: &str = "config";

fn load_credentials() -> Result<(String, ApiCredentials), String> {
    let private_key = std::env::var("POLY_PRIVATE_KEY")
        .map_err(|_| "POLY_PRIVATE_KEY is not set")?;
    if private_key.trim_start_matches("0x").len() < 64 {
        return Err("POLY_PRIVATE_KEY is too short — expected 32-byte hex key".into());
    }
    let api_key = std::env::var("POLY_API_KEY")
        .map_err(|_| "POLY_API_KEY is not set")?;
    let api_secret = std::env::var("POLY_API_SECRET")
        .map_err(|_| "POLY_API_SECRET is not set")?;
    BASE64
        .decode(&api_secret)
        .map_err(|_| "POLY_API_SECRET is not valid base64")?;
    let api_passphrase = std::env::var("POLY_API_PASSPHRASE")
        .map_err(|_| "POLY_API_PASSPHRASE is not set")?;
    Ok((private_key, ApiCredentials { api_key, secret: api_secret, passphrase: api_passphrase }))
}

#[tokio::main]
async fn main() -> io::Result<()> {
    let config: AppConfig = load_config(Path::new(CONFIG_PATH)).expect("failed to load config");

    let port = config.visualization.prometheus_port;
    PrometheusBuilder::new()
        .with_http_listener(([0, 0, 0, 0], port))
        .install()
        .expect("failed to start Prometheus exporter");

    let exec_config = &config.execution.polymarket;

    // Load and validate credentials at startup — fail fast if execution is enabled
    // but credentials are missing or malformed.
    let (exec_enabled, private_key, exec_credentials) =
        if exec_config.enabled && !exec_config.funder.is_empty() {
            match load_credentials() {
                Ok((pk, creds)) => (true, pk, Some(creds)),
                Err(e) => {
                    eprintln!("fatal: execution is enabled but credentials are invalid: {e}");
                    std::process::exit(1);
                }
            }
        } else {
            (false, String::new(), None)
        };

    // Init TUI
    let (mut terminal, mut state) = tui::init()?;

    // Set config values for display
    state.set_config_from_app(
        &config.logging.level,
        config.visualization.prometheus_port,
        &config.visualization.output_dir,
        &config.data.polymarket.tags,
        config.data.polymarket.auto_fetch_limit,
    );

    // Fetch markets for config tab + strategy
    let tags = &config.data.polymarket.tags;
    let limit = config.data.polymarket.auto_fetch_limit;
    let gamma = GammaClient::new();

    let all_events = fetch_events(&gamma, limit, tags).await;
    let asset_ids = resolve_asset_ids(&config, &all_events);

    // Populate config tab
    let selectable = build_selectable(&all_events);
    state.set_select_events(selectable, &asset_ids);

    let output_dir = PathBuf::from(&config.visualization.output_dir);

    // Start data feed
    let (tx, _) = broadcast::channel::<MarketEvent>(4096);
    let rx_sink = tx.subscribe();
    let _sink = glitch_viz::sink::start_jsonl_sink(rx_sink, output_dir);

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

    if !asset_ids.is_empty() {
        let polymarket = Polymarket;
        let _feed = polymarket.start(ConnectorConfig { symbols: asset_ids.clone() }, tx.clone());
    }

    // Aggregator (Phase 2 demo): build a symbol-map-backed aggregator with the
    // Binance connector registered and subscribe to "BTC" so events flow under
    // the user-facing asset name. The receiver is held by a background task
    // that logs each event via tracing (visible at RUST_LOG=glitch_aggregator=debug).
    // Engine consumers in Phase 3 will replace this demo subscriber.
    match SymbolMap::load(Path::new(CONFIG_PATH).join("symbols.toml").as_path()) {
        Ok(map) => {
            let mut connectors: HashMap<glitch_core::Venue, Arc<dyn Exchange>> = HashMap::new();
            connectors.insert(glitch_core::Venue::Binance, Arc::new(Binance));
            let agg = Aggregator::new(
                map,
                RoutingPolicy::default(),
                BrokerMap::new(),
                static_ref_prices(HashMap::new()),
                connectors,
            );
            match agg.subscribe("BTC").await {
                Ok(mut rx) => {
                    state.push_log(
                        LogLevel::Info,
                        "aggregator: subscribed to BTC via Binance".into(),
                    );
                    tokio::spawn(async move {
                        loop {
                            match rx.recv().await {
                                Ok(event) => {
                                    tracing::debug!(
                                        asset = %event.asset,
                                        venue = %event.venue_used,
                                        ts = %event.inner.timestamp(),
                                        "aggregator event under user-facing asset name",
                                    );
                                }
                                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                                Err(broadcast::error::RecvError::Closed) => break,
                            }
                        }
                    });
                }
                Err(e) => {
                    state.push_log(LogLevel::Warn, format!("aggregator subscribe failed: {e}"));
                }
            }
        }
        Err(e) => {
            state.push_log(LogLevel::Warn, format!("aggregator disabled: {e}"));
        }
    }

    // Execution events channel
    let (exec_tx, _exec_rx) = mpsc::unbounded_channel::<ExecEvent>();

    // Setup broker + strategy if execution is enabled
    let mut broker: Option<PolymarketBroker> = None;
    let mut risk_service: Option<Arc<RiskService>> = None;
    let mut account_state: Option<Arc<AccountState>> = None;
    let mut strategy = ContrarianClose::new(Decimal::new(10, 0)); // $10 per trade

    if exec_enabled {
        let creds = exec_credentials.expect("credentials present when exec_enabled");

        let poly_config = PolymarketConfig {
            host: exec_config.host.clone(),
            chain_id: 137,
            private_key: private_key.clone(),
            credentials: creds.clone(),
            funder: exec_config.funder.clone(),
            signature_type: match exec_config.signature_type {
                0 => glitch_execution_polymarket::types::SignatureType::Eoa,
                1 => glitch_execution_polymarket::types::SignatureType::PolyProxy,
                _ => glitch_execution_polymarket::types::SignatureType::GnosisSafe,
            },
        };

        let mut b = PolymarketBroker::new(poly_config);
        b.start_heartbeat();

        // Build the per-account RiskService + AccountState. The service
        // shares the broker's PositionMonitor so risk and execution see the
        // same fills. Register a permissive envelope for the synthetic
        // "tui" strategy that owns TUI-originated orders.
        let svc = Arc::new(RiskService::from_defaults());
        let state = Arc::new(AccountState::new(
            Decimal::from(1000u32),
            b.monitor(),
        ));
        state
            .register_strategy(
                "tui".into(),
                RiskEnvelope {
                    max_orders_per_minute: Some(30),
                    cooldown_seconds: Some(1),
                    ..Default::default()
                },
            )
            .await;
        risk_service = Some(svc);
        account_state = Some(state);

        // Start user WebSocket for order/trade updates
        let exec_tx_ws = exec_tx.clone();
        let ws_creds = creds.clone();
        tokio::spawn(async move {
            let mut ws = UserWsHandle::spawn(ws_creds, vec![]);
            while let Some(event) = ws.rx.recv().await {
                match event {
                    glitch_execution_polymarket::types::UserEvent::Trade(t) => {
                        let price: Decimal = t.price.parse().unwrap_or_default();
                        let size: Decimal = t.size.parse().unwrap_or_default();
                        let _ = exec_tx_ws.send(ExecEvent::Fill {
                            trade_id: t.id,
                            token_id: t.asset_id,
                            side: t.side,
                            price,
                            size,
                            status: t.status,
                        });
                    }
                    glitch_execution_polymarket::types::UserEvent::Order(o) => {
                        let size_matched: Decimal = o.size_matched.parse().unwrap_or_default();
                        match o.event_type.as_str() {
                            "PLACEMENT" => {
                                let price: Decimal = o.price.parse().unwrap_or_default();
                                let orig: Decimal = o.original_size.parse().unwrap_or_default();
                                let side = if o.side == "BUY" { glitch_core::Side::Buy } else { glitch_core::Side::Sell };
                                let _ = exec_tx_ws.send(ExecEvent::OrderPlaced {
                                    order_id: o.id,
                                    token_id: o.asset_id,
                                    side,
                                    price,
                                    size: orig,
                                });
                            }
                            "UPDATE" => {
                                let _ = exec_tx_ws.send(ExecEvent::OrderUpdate {
                                    order_id: o.id,
                                    size_matched,
                                    status: "PARTIAL".into(),
                                });
                            }
                            "CANCELLATION" => {
                                let _ = exec_tx_ws.send(ExecEvent::OrderCancelled {
                                    order_id: o.id,
                                });
                            }
                            _ => {}
                        }
                    }
                }
            }
        });

        exec_tx.send(ExecEvent::Log {
            level: LogLevel::Info,
            message: "execution enabled, broker + heartbeat started".into(),
        }).ok();

        broker = Some(b);
    } else {
        exec_tx.send(ExecEvent::Log {
            level: LogLevel::Warn,
            message: "execution disabled — set POLY_* env vars and enable in config".into(),
        }).ok();
    }

    // Register 5m/15m BTC markets for strategy
    register_strategy_markets(&mut strategy, &all_events);

    exec_tx.send(ExecEvent::Log {
        level: LogLevel::Info,
        message: format!("strategy registered {} markets", strategy.market_count()),
    }).ok();

    // Strategy event processing task
    let mut rx_strategy = tx.subscribe();
    let _exec_tx_strat = exec_tx.clone();
    tokio::spawn(async move {
        loop {
            match rx_strategy.recv().await {
                Ok(_event) => {
                    // Strategy signal processing will be wired here
                    // when the strategy runs in its own task
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    // Main TUI loop
    loop {
        let market_rx = tx.subscribe();
        let (_new_exec_tx, new_exec_rx) = mpsc::unbounded_channel::<ExecEvent>();
        // Forward any pending events from the original exec_tx
        let result = tui::run(&mut terminal, &mut state, market_rx, new_exec_rx).await?;

        match result {
            Some(TuiAction::SubscribeMarkets(new_ids)) => {
                // Start tracking new markets immediately (additional WS connection)
                let polymarket = Polymarket;
                let _h = polymarket.start(
                    ConnectorConfig { symbols: new_ids.clone() },
                    tx.clone(),
                );
                state.push_log(LogLevel::Info, format!("subscribed to {} new tokens", new_ids.len()));
            }
            Some(TuiAction::ConfigSaved(new_ids)) => {
                save_asset_ids_to_config(CONFIG_PATH, &new_ids);
                state.push_log(LogLevel::Info, format!("saved {} markets to config", new_ids.len() / 2));
            }
            Some(TuiAction::PlaceOrder { token_id, side, price, size }) => {
                let name = state.registry.short_name(&token_id);
                let outcome = state.registry.outcome(&token_id);
                if let Some(ref b) = broker {
                    let intent = OrderIntent {
                        strategy_id: "tui".into(),
                        asset: name.clone(),
                        side,
                        size: SizeSpec::BaseQty { value: size },
                        leverage: None,
                        kind: IntentKind::LimitOrder,
                        venue_hint: Some(glitch_core::Venue::Polymarket),
                        limit: Some(price),
                        time_in_force: Tif::Gtc,
                    };
                    let risk_ok = match (&risk_service, &account_state) {
                        (Some(svc), Some(acct)) => match svc.check(&intent, acct).await {
                            Ok(()) => true,
                            Err(e) => {
                                state.push_log(LogLevel::Warn, format!("risk rejected: {e}"));
                                false
                            }
                        },
                        _ => true,
                    };
                    if !risk_ok {
                        continue;
                    }
                    let order = glitch_execution::OrderRequest {
                        token_id: token_id.clone(),
                        side,
                        price,
                        size,
                        order_type: glitch_execution::ExecOrderType::Gtc,
                        expiration: None,
                        post_only: false,
                    };
                    match b.place_order(order).await {
                        Ok(resp) => {
                            state.push_log(LogLevel::Info, format!(
                                "order placed: {} {} {} @{} x{} → {}",
                                name, outcome, if side == glitch_core::Side::Buy { "BUY" } else { "SELL" },
                                price, size, resp.status,
                            ));
                        }
                        Err(e) => {
                            state.push_log(LogLevel::Error, format!("order failed: {e}"));
                        }
                    }
                } else {
                    state.push_log(LogLevel::Warn, "execution disabled — cannot place order".into());
                }
            }
            None => break, // quit
        }
    }

    if let Some(ref mut b) = broker {
        b.stop_heartbeat();
    }

    tui::teardown(terminal)?;
    Ok(())
}

async fn fetch_events(gamma: &GammaClient, limit: u32, tags: &[String]) -> Vec<GammaEvent> {
    let mut all = Vec::new();
    let mut seen = HashSet::new();
    for tag in tags {
        if let Ok(events) = gamma.get_events(&EventQuery {
            active: Some(true), closed: Some(false),
            order: Some("volume".into()), ascending: Some(false),
            limit: Some(limit),
            tag_slug: if tag.is_empty() { None } else { Some(tag.clone()) },
            ..Default::default()
        }).await {
            for e in events {
                if seen.insert(e.id.clone()) { all.push(e); }
            }
        }
    }
    all
}

fn resolve_asset_ids(config: &AppConfig, events: &[GammaEvent]) -> Vec<String> {
    if let Ok(ids) = std::env::var("POLYMARKET_ASSET_IDS") {
        let ids: Vec<String> = ids.split(',').map(|s| s.trim().into()).filter(|s: &String| !s.is_empty()).collect();
        if !ids.is_empty() { return ids; }
    }
    if !config.data.polymarket.asset_ids.is_empty() {
        return config.data.polymarket.asset_ids.clone();
    }
    events.iter()
        .flat_map(|e| &e.markets)
        .filter(|m| m.active && !m.closed && m.enable_order_book)
        .flat_map(|m| &m.clob_token_ids)
        .cloned()
        .collect()
}

fn build_selectable(events: &[GammaEvent]) -> Vec<glitch_viz::tui::SelectableEvent> {
    events.iter()
        .filter(|e| !e.markets.is_empty())
        .map(|event| {
            let questions: Vec<glitch_viz::tui::SelectableQuestion> = event.markets.iter()
                .filter(|m| m.active && !m.closed && m.enable_order_book && !m.clob_token_ids.is_empty())
                .map(|m| {
                    let outcomes = m.clob_token_ids.iter().enumerate()
                        .map(|(i, tid)| glitch_viz::tui::OutcomeToken {
                            label: m.outcomes.get(i).cloned().unwrap_or_else(|| format!("Outcome {}", i + 1)),
                            token_id: tid.clone(),
                        }).collect();
                    glitch_viz::tui::SelectableQuestion {
                        question: m.question.clone(), outcomes, selected: false,
                    }
                }).collect();
            let single = questions.len() == 1;
            glitch_viz::tui::SelectableEvent { title: event.title.clone(), questions, expanded: single }
        })
        .filter(|e| !e.questions.is_empty())
        .collect()
}

fn register_strategy_markets(strategy: &mut ContrarianClose, events: &[GammaEvent]) {
    for event in events {
        // Only register BTC 5m/15m Up/Down markets
        let is_btc_short = event.title.contains("Bitcoin Up or Down")
            || event.title.contains("BTC Up or Down");
        if !is_btc_short { continue; }

        for market in &event.markets {
            if !market.active || market.closed || market.clob_token_ids.len() != 2 {
                continue;
            }

            // Parse end_time from the market (Gamma API returns endDate as ISO 8601)
            // For now, use a placeholder — in production, parse from market metadata
            let end_time: DateTime<Utc> = Utc::now() + chrono::Duration::minutes(5);

            strategy.add_market(MarketPair {
                question: market.question.clone(),
                end_time,
                token_a: TokenSide {
                    token_id: market.clob_token_ids[0].clone(),
                    label: market.outcomes.first().cloned().unwrap_or("Up".into()),
                    bid: Decimal::ZERO,
                    ask: Decimal::ZERO,
                },
                token_b: TokenSide {
                    token_id: market.clob_token_ids[1].clone(),
                    label: market.outcomes.get(1).cloned().unwrap_or("Down".into()),
                    bid: Decimal::ZERO,
                    ask: Decimal::ZERO,
                },
            });
        }
    }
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
