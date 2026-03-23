use std::collections::{HashMap, VecDeque};

use chrono::{DateTime, Utc};
use glitch_core::{MarketEvent, Side};
use rust_decimal::Decimal;

const MAX_LOG_ENTRIES: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Select,
    Running,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Markets,
    Orders,
    Fills,
    Log,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Markets, Tab::Orders, Tab::Fills, Tab::Log];

    pub fn label(&self) -> &'static str {
        match self {
            Tab::Markets => "Markets",
            Tab::Orders => "Orders",
            Tab::Fills => "Fills",
            Tab::Log => "Log",
        }
    }
}

// Market selection state
pub struct SelectableMarket {
    pub event_title: String,
    pub question: String,
    pub token_ids: Vec<String>,
    pub selected: bool,
}

pub struct TuiState {
    // Phase
    pub phase: Phase,

    // Selection phase
    pub available_markets: Vec<SelectableMarket>,
    pub select_cursor: usize,
    pub select_loading: bool,
    pub select_error: Option<String>,

    // Running phase
    pub active_tab: Tab,
    pub markets: HashMap<String, MarketState>,
    pub orders: Vec<OrderState>,
    pub fills: VecDeque<FillEntry>,
    pub log: VecDeque<LogEntry>,
    pub heartbeat_ok: bool,
    pub last_heartbeat: Option<DateTime<Utc>>,
    pub event_count: u64,
    pub events_dropped: u64,
}

pub struct MarketState {
    pub symbol: String,
    pub bid: Decimal,
    pub ask: Decimal,
    pub last_price: Decimal,
    pub trade_count: u64,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone)]
pub struct OrderState {
    pub order_id: String,
    pub token_id: String,
    pub side: Side,
    pub price: Decimal,
    pub size: Decimal,
    pub filled: Decimal,
    pub status: String,
    pub timestamp: DateTime<Utc>,
}

#[derive(Clone)]
pub struct FillEntry {
    pub trade_id: String,
    pub token_id: String,
    pub side: String,
    pub price: Decimal,
    pub size: Decimal,
    pub status: String,
    pub timestamp: DateTime<Utc>,
}

#[derive(Clone)]
pub struct LogEntry {
    pub timestamp: DateTime<Utc>,
    pub level: LogLevel,
    pub message: String,
}

#[derive(Debug, Clone, Copy)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone)]
pub enum ExecEvent {
    OrderPlaced {
        order_id: String,
        token_id: String,
        side: Side,
        price: Decimal,
        size: Decimal,
    },
    OrderUpdate {
        order_id: String,
        size_matched: Decimal,
        status: String,
    },
    OrderCancelled {
        order_id: String,
    },
    Fill {
        trade_id: String,
        token_id: String,
        side: String,
        price: Decimal,
        size: Decimal,
        status: String,
    },
    HeartbeatOk,
    HeartbeatFailed {
        reason: String,
    },
    Log {
        level: LogLevel,
        message: String,
    },
}

impl TuiState {
    pub fn new() -> Self {
        Self {
            phase: Phase::Select,
            available_markets: Vec::new(),
            select_cursor: 0,
            select_loading: true,
            select_error: None,
            active_tab: Tab::Markets,
            markets: HashMap::new(),
            orders: Vec::new(),
            fills: VecDeque::new(),
            log: VecDeque::new(),
            heartbeat_ok: false,
            last_heartbeat: None,
            event_count: 0,
            events_dropped: 0,
        }
    }

    // --- Selection phase ---

    pub fn set_available_markets(&mut self, markets: Vec<SelectableMarket>) {
        self.available_markets = markets;
        self.select_loading = false;
        self.select_cursor = 0;
    }

    pub fn set_select_error(&mut self, err: String) {
        self.select_error = Some(err);
        self.select_loading = false;
    }

    pub fn select_move_up(&mut self) {
        if self.select_cursor > 0 {
            self.select_cursor -= 1;
        }
    }

    pub fn select_move_down(&mut self) {
        if !self.available_markets.is_empty() && self.select_cursor < self.available_markets.len() - 1 {
            self.select_cursor += 1;
        }
    }

    pub fn select_toggle(&mut self) {
        if let Some(m) = self.available_markets.get_mut(self.select_cursor) {
            m.selected = !m.selected;
        }
    }

    pub fn select_all(&mut self) {
        let all_selected = self.available_markets.iter().all(|m| m.selected);
        for m in &mut self.available_markets {
            m.selected = !all_selected;
        }
    }

    pub fn selected_token_ids(&self) -> Vec<String> {
        self.available_markets
            .iter()
            .filter(|m| m.selected)
            .flat_map(|m| m.token_ids.clone())
            .collect()
    }

    pub fn selected_count(&self) -> usize {
        self.available_markets.iter().filter(|m| m.selected).count()
    }

    pub fn start_running(&mut self) {
        self.phase = Phase::Running;
        self.push_log(
            LogLevel::Info,
            format!("subscribed to {} markets", self.selected_count()),
        );
    }

    // --- Running phase ---

    pub fn next_tab(&mut self) {
        let idx = Tab::ALL.iter().position(|t| *t == self.active_tab).unwrap_or(0);
        self.active_tab = Tab::ALL[(idx + 1) % Tab::ALL.len()];
    }

    pub fn prev_tab(&mut self) {
        let idx = Tab::ALL.iter().position(|t| *t == self.active_tab).unwrap_or(0);
        self.active_tab = Tab::ALL[(idx + Tab::ALL.len() - 1) % Tab::ALL.len()];
    }

    pub fn on_market_event(&mut self, event: &MarketEvent) {
        self.event_count += 1;
        let now = Utc::now();

        match event {
            MarketEvent::QuoteUpdate(q) => {
                let key = q.symbol.to_string();
                let entry = self.markets.entry(key.clone()).or_insert(MarketState {
                    symbol: key,
                    bid: Decimal::ZERO,
                    ask: Decimal::ZERO,
                    last_price: Decimal::ZERO,
                    trade_count: 0,
                    updated_at: now,
                });
                entry.bid = q.bid_price;
                entry.ask = q.ask_price;
                entry.updated_at = now;
            }
            MarketEvent::Trade(t) => {
                let key = t.symbol.to_string();
                let entry = self.markets.entry(key.clone()).or_insert(MarketState {
                    symbol: key,
                    bid: Decimal::ZERO,
                    ask: Decimal::ZERO,
                    last_price: Decimal::ZERO,
                    trade_count: 0,
                    updated_at: now,
                });
                entry.last_price = t.price;
                entry.trade_count += 1;
                entry.updated_at = now;
            }
        }
    }

    pub fn on_exec_event(&mut self, event: ExecEvent) {
        match event {
            ExecEvent::OrderPlaced { order_id, token_id, side, price, size } => {
                self.orders.push(OrderState {
                    order_id,
                    token_id,
                    side,
                    price,
                    size,
                    filled: Decimal::ZERO,
                    status: "LIVE".into(),
                    timestamp: Utc::now(),
                });
            }
            ExecEvent::OrderUpdate { order_id, size_matched, status } => {
                if let Some(o) = self.orders.iter_mut().find(|o| o.order_id == order_id) {
                    o.filled = size_matched;
                    o.status = status;
                }
            }
            ExecEvent::OrderCancelled { order_id } => {
                if let Some(o) = self.orders.iter_mut().find(|o| o.order_id == order_id) {
                    o.status = "CANCELLED".into();
                }
            }
            ExecEvent::Fill { trade_id, token_id, side, price, size, status } => {
                self.fills.push_front(FillEntry {
                    trade_id,
                    token_id,
                    side,
                    price,
                    size,
                    status,
                    timestamp: Utc::now(),
                });
                if self.fills.len() > MAX_LOG_ENTRIES {
                    self.fills.pop_back();
                }
            }
            ExecEvent::HeartbeatOk => {
                self.heartbeat_ok = true;
                self.last_heartbeat = Some(Utc::now());
            }
            ExecEvent::HeartbeatFailed { reason } => {
                self.heartbeat_ok = false;
                self.push_log(LogLevel::Error, format!("heartbeat failed: {reason}"));
            }
            ExecEvent::Log { level, message } => {
                self.push_log(level, message);
            }
        }
    }

    pub fn push_log(&mut self, level: LogLevel, message: String) {
        self.log.push_front(LogEntry {
            timestamp: Utc::now(),
            level,
            message,
        });
        if self.log.len() > MAX_LOG_ENTRIES {
            self.log.pop_back();
        }
    }
}
