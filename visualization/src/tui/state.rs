use std::collections::{HashMap, HashSet, VecDeque};

use chrono::{DateTime, Utc};
use glitch_core::{MarketEvent, Side};
use rust_decimal::Decimal;

const MAX_LOG_ENTRIES: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Markets,
    Orders,
    Fills,
    Log,
    Config,
}

impl Tab {
    pub const ALL: [Tab; 5] = [Tab::Markets, Tab::Orders, Tab::Fills, Tab::Log, Tab::Config];

    pub fn label(&self) -> &'static str {
        match self {
            Tab::Markets => "Markets",
            Tab::Orders => "Orders",
            Tab::Fills => "Fills",
            Tab::Log => "Log",
            Tab::Config => "Config",
        }
    }
}

// ── Config sub-views ────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigView {
    Overview,
    MarketSelect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigItem {
    LogLevel,
    PrometheusPort,
    OutputDir,
    Tags,
    AutoFetchLimit,
    MarketSelection,
}

impl ConfigItem {
    pub const ALL: [ConfigItem; 6] = [
        ConfigItem::LogLevel,
        ConfigItem::PrometheusPort,
        ConfigItem::OutputDir,
        ConfigItem::Tags,
        ConfigItem::AutoFetchLimit,
        ConfigItem::MarketSelection,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            ConfigItem::LogLevel => "Log Level",
            ConfigItem::PrometheusPort => "Prometheus Port",
            ConfigItem::OutputDir => "Output Directory",
            ConfigItem::Tags => "Market Tags",
            ConfigItem::AutoFetchLimit => "Auto-Fetch Limit",
            ConfigItem::MarketSelection => "Market Selection",
        }
    }
}

// ── Selection types ─────────────────────────────────────────

pub struct SelectableEvent {
    pub title: String,
    pub questions: Vec<SelectableQuestion>,
    pub expanded: bool,
}

pub struct SelectableQuestion {
    pub question: String,
    pub outcomes: Vec<OutcomeToken>,
    pub selected: bool,
}

pub struct OutcomeToken {
    pub label: String,
    pub token_id: String,
}

pub enum SelectRow {
    Event(usize),
    Question(usize, usize),
}

// ── Token name registry ─────────────────────────────────────

#[derive(Default)]
pub struct TokenRegistry {
    map: HashMap<String, TokenLabel>,
}

#[derive(Clone)]
pub struct TokenLabel {
    pub question: String,
    pub outcome: String,
}

impl TokenRegistry {
    pub fn register(&mut self, token_id: &str, question: &str, outcome: &str) {
        self.map.insert(
            token_id.to_string(),
            TokenLabel { question: question.to_string(), outcome: outcome.to_string() },
        );
    }

    pub fn display_name(&self, token_id: &str) -> String {
        if let Some(l) = self.map.get(token_id) {
            format!("{} ({})", l.question, l.outcome)
        } else {
            truncate_id(token_id)
        }
    }

    pub fn short_name(&self, token_id: &str) -> String {
        self.map.get(token_id).map(|l| l.question.clone()).unwrap_or_else(|| truncate_id(token_id))
    }

    pub fn outcome(&self, token_id: &str) -> String {
        self.map.get(token_id).map(|l| l.outcome.clone()).unwrap_or_else(|| "?".into())
    }
}

fn truncate_id(s: &str) -> String {
    if s.len() <= 12 { s.to_string() } else { format!("{}…", &s[..11]) }
}

fn is_short_term_title(title: &str) -> bool {
    let t = title.to_lowercase();
    t.contains("up or down")
        || t.contains("5m")
        || t.contains("15m")
        || t.contains("5 min")
        || t.contains("15 min")
        || t.contains("1 hour")
        || t.contains("1h")
}

// ── Main state ──────────────────────────────────────────────

pub struct TuiState {
    pub active_tab: Tab,
    pub registry: TokenRegistry,

    // Config tab
    pub config_view: ConfigView,
    pub config_cursor: usize,
    pub config_values: ConfigValues,

    // Market selector (sub-screen of config)
    pub select_events: Vec<SelectableEvent>,
    pub select_cursor: usize,
    pub select_scroll: usize,
    pub select_view_height: usize,
    pub select_loading: bool,
    pub select_error: Option<String>,
    pub select_dirty: bool,

    // Markets tab
    pub market_cursor: usize,
    pub order_form: Option<OrderForm>,

    // Running state
    pub markets: HashMap<String, MarketState>,
    pub orders: Vec<OrderState>,
    pub fills: VecDeque<FillEntry>,
    pub log: VecDeque<LogEntry>,
    pub heartbeat_ok: bool,
    pub last_heartbeat: Option<DateTime<Utc>>,
    pub event_count: u64,
    pub events_dropped: u64,
}

/// Snapshot of editable config values for display.
pub struct ConfigValues {
    pub log_level: String,
    pub prometheus_port: u16,
    pub output_dir: String,
    pub tags: Vec<String>,
    pub auto_fetch_limit: u32,
    pub selected_market_count: usize,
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
    OrderPlaced { order_id: String, token_id: String, side: Side, price: Decimal, size: Decimal },
    OrderUpdate { order_id: String, size_matched: Decimal, status: String },
    OrderCancelled { order_id: String },
    Fill { trade_id: String, token_id: String, side: String, price: Decimal, size: Decimal, status: String },
    HeartbeatOk,
    HeartbeatFailed { reason: String },
    Log { level: LogLevel, message: String },
}

#[derive(Debug)]
pub enum TuiAction {
    ConfigSaved(Vec<String>),
    PlaceOrder {
        token_id: String,
        side: Side,
        price: Decimal,
        size: Decimal,
    },
    /// New markets were selected — caller should subscribe to these token IDs immediately.
    SubscribeMarkets(Vec<String>),
}

// ── Order form ──────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderFormField {
    Side,
    Price,
    Size,
}

impl OrderFormField {
    pub const ALL: [OrderFormField; 3] = [
        OrderFormField::Side,
        OrderFormField::Price,
        OrderFormField::Size,
    ];

    pub fn next(self) -> Self {
        match self {
            Self::Side => Self::Price,
            Self::Price => Self::Size,
            Self::Size => Self::Side,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Side => Self::Size,
            Self::Price => Self::Side,
            Self::Size => Self::Price,
        }
    }
}

pub struct OrderForm {
    pub token_id: String,
    pub market_name: String,
    pub outcome: String,
    pub active_field: OrderFormField,
    pub side: Side,
    pub price_input: String,
    pub size_input: String,
    pub error: Option<String>,
}

impl OrderForm {
    pub fn new(token_id: String, market_name: String, outcome: String, current_ask: Decimal) -> Self {
        Self {
            token_id,
            market_name,
            outcome,
            active_field: OrderFormField::Price,
            side: Side::Buy,
            price_input: if current_ask.is_zero() { String::new() } else { current_ask.to_string() },
            size_input: "10".into(),
            error: None,
        }
    }

    pub fn toggle_side(&mut self) {
        self.side = match self.side {
            Side::Buy => Side::Sell,
            Side::Sell => Side::Buy,
        };
    }

    pub fn type_char(&mut self, c: char) {
        match self.active_field {
            OrderFormField::Side => {} // toggle only
            OrderFormField::Price => {
                if c.is_ascii_digit() || c == '.' {
                    self.price_input.push(c);
                }
            }
            OrderFormField::Size => {
                if c.is_ascii_digit() || c == '.' {
                    self.size_input.push(c);
                }
            }
        }
    }

    pub fn backspace(&mut self) {
        match self.active_field {
            OrderFormField::Side => {}
            OrderFormField::Price => { self.price_input.pop(); }
            OrderFormField::Size => { self.size_input.pop(); }
        }
    }

    pub fn validate(&self) -> Result<(Decimal, Decimal), String> {
        let price: Decimal = self.price_input.parse()
            .map_err(|_| format!("invalid price: '{}'", self.price_input))?;
        let size: Decimal = self.size_input.parse()
            .map_err(|_| format!("invalid size: '{}'", self.size_input))?;

        if price <= Decimal::ZERO || price >= Decimal::ONE {
            return Err("price must be between 0 and 1".into());
        }
        if size <= Decimal::ZERO {
            return Err("size must be positive".into());
        }
        Ok((price, size))
    }
}

impl TuiState {
    pub fn new() -> Self {
        Self {
            active_tab: Tab::Markets,
            registry: TokenRegistry::default(),
            config_view: ConfigView::Overview,
            config_cursor: 0,
            config_values: ConfigValues {
                log_level: "info".into(),
                prometheus_port: 9000,
                output_dir: "data_output".into(),
                tags: vec!["crypto".into()],
                auto_fetch_limit: 10,
                selected_market_count: 0,
            },
            select_events: Vec::new(),
            select_cursor: 0,
            select_scroll: 0,
            select_view_height: 20,
            select_loading: false,
            select_error: None,
            select_dirty: false,
            market_cursor: 0,
            order_form: None,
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

    pub fn set_config_from_app(&mut self, log_level: &str, port: u16, output_dir: &str, tags: &[String], limit: u32) {
        self.config_values.log_level = log_level.into();
        self.config_values.prometheus_port = port;
        self.config_values.output_dir = output_dir.into();
        self.config_values.tags = tags.to_vec();
        self.config_values.auto_fetch_limit = limit;
    }

    // ── Tabs ────────────────────────────────────────────────

    pub fn next_tab(&mut self) {
        if self.config_view == ConfigView::MarketSelect { return; }
        let idx = Tab::ALL.iter().position(|t| *t == self.active_tab).unwrap_or(0);
        self.active_tab = Tab::ALL[(idx + 1) % Tab::ALL.len()];
    }

    pub fn prev_tab(&mut self) {
        if self.config_view == ConfigView::MarketSelect { return; }
        let idx = Tab::ALL.iter().position(|t| *t == self.active_tab).unwrap_or(0);
        self.active_tab = Tab::ALL[(idx + Tab::ALL.len() - 1) % Tab::ALL.len()];
    }

    // ── Markets tab ──────────────────────────────────────────

    pub fn sorted_market_keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.markets.keys().cloned().collect();
        keys.sort();
        keys
    }

    pub fn market_move_up(&mut self) {
        if self.market_cursor > 0 { self.market_cursor -= 1; }
    }

    pub fn market_move_down(&mut self) {
        let max = self.markets.len();
        if max > 0 && self.market_cursor < max - 1 { self.market_cursor += 1; }
    }

    pub fn open_order_form(&mut self) {
        let keys = self.sorted_market_keys();
        if let Some(token_id) = keys.get(self.market_cursor) {
            let name = self.registry.short_name(token_id);
            let outcome = self.registry.outcome(token_id);
            let ask = self.markets.get(token_id).map(|m| m.ask).unwrap_or(Decimal::ZERO);
            self.order_form = Some(OrderForm::new(token_id.clone(), name, outcome, ask));
        }
    }

    pub fn close_order_form(&mut self) {
        self.order_form = None;
    }

    // ── Config overview ─────────────────────────────────────

    pub fn config_overview_up(&mut self) {
        if self.config_cursor > 0 { self.config_cursor -= 1; }
    }

    pub fn config_overview_down(&mut self) {
        if self.config_cursor < ConfigItem::ALL.len() - 1 { self.config_cursor += 1; }
    }

    pub fn config_overview_enter(&mut self) {
        if let Some(ConfigItem::MarketSelection) = ConfigItem::ALL.get(self.config_cursor) {
            self.config_view = ConfigView::MarketSelect;
        }
    }

    // ── Market selector ─────────────────────────────────────

    pub fn set_select_events(&mut self, events: Vec<SelectableEvent>, current_ids: &[String]) {
        let current: HashSet<&str> = current_ids.iter().map(|s| s.as_str()).collect();

        for event in &events {
            for q in &event.questions {
                for ot in &q.outcomes {
                    self.registry.register(&ot.token_id, &q.question, &ot.label);
                }
            }
        }

        self.select_events = events;

        // Mark currently selected
        for event in &mut self.select_events {
            for q in &mut event.questions {
                q.selected = q.outcomes.iter().any(|o| current.contains(o.token_id.as_str()));
            }
        }

        self.sort_select_events();
        self.config_values.selected_market_count = self.select_selected_count();
        self.select_loading = false;
        self.select_cursor = 0;
        self.select_scroll = 0;
        self.select_dirty = false;
    }

    /// Sort events: selected first, then short-term (5m/15m/1h), then rest.
    fn sort_select_events(&mut self) {
        self.select_events.sort_by(|a, b| {
            let a_selected = a.questions.iter().any(|q| q.selected);
            let b_selected = b.questions.iter().any(|q| q.selected);
            let a_short = is_short_term_title(&a.title);
            let b_short = is_short_term_title(&b.title);

            // Selected first
            match (a_selected, b_selected) {
                (true, false) => return std::cmp::Ordering::Less,
                (false, true) => return std::cmp::Ordering::Greater,
                _ => {}
            }
            // Then short-term
            match (a_short, b_short) {
                (true, false) => return std::cmp::Ordering::Less,
                (false, true) => return std::cmp::Ordering::Greater,
                _ => {}
            }
            a.title.cmp(&b.title)
        });
    }

    pub fn set_select_error(&mut self, err: String) {
        self.select_error = Some(err);
        self.select_loading = false;
    }

    pub fn select_visible_rows(&self) -> Vec<SelectRow> {
        let mut rows = Vec::new();
        for (ei, event) in self.select_events.iter().enumerate() {
            rows.push(SelectRow::Event(ei));
            if event.expanded {
                for (qi, _) in event.questions.iter().enumerate() {
                    rows.push(SelectRow::Question(ei, qi));
                }
            }
        }
        rows
    }

    pub fn select_move_up(&mut self) {
        if self.select_cursor > 0 { self.select_cursor -= 1; }
        self.select_adjust_scroll();
    }

    pub fn select_move_down(&mut self) {
        let max = self.select_visible_rows().len();
        if max > 0 && self.select_cursor < max - 1 { self.select_cursor += 1; }
        self.select_adjust_scroll();
    }

    fn select_adjust_scroll(&mut self) {
        let h = self.select_view_height;
        if h == 0 { return; }
        if self.select_cursor < self.select_scroll {
            self.select_scroll = self.select_cursor;
        }
        if self.select_cursor >= self.select_scroll + h {
            self.select_scroll = self.select_cursor - h + 1;
        }
    }

    /// Toggle selection. Returns newly selected token IDs (empty if deselected or expanded).
    pub fn select_toggle(&mut self) -> Vec<String> {
        let rows = self.select_visible_rows();
        if let Some(row) = rows.get(self.select_cursor) {
            match row {
                SelectRow::Event(ei) => {
                    if let Some(e) = self.select_events.get_mut(*ei) {
                        e.expanded = !e.expanded;
                    }
                }
                SelectRow::Question(ei, qi) => {
                    let ei = *ei;
                    let qi = *qi;
                    if let Some(q) = self.select_events.get_mut(ei).and_then(|e| e.questions.get_mut(qi)) {
                        q.selected = !q.selected;
                        self.select_dirty = true;
                        if q.selected {
                            return q.outcomes.iter().map(|o| o.token_id.clone()).collect();
                        }
                    }
                }
            }
        }
        vec![]
    }

    pub fn select_all(&mut self) {
        let all = self.select_events.iter().all(|e| e.questions.iter().all(|q| q.selected));
        for event in &mut self.select_events {
            for q in &mut event.questions { q.selected = !all; }
        }
        self.select_dirty = true;
    }

    pub fn select_back(&mut self) {
        self.config_view = ConfigView::Overview;
        self.config_values.selected_market_count = self.select_selected_count();
    }

    pub fn select_selected_ids(&self) -> Vec<String> {
        self.select_events.iter()
            .flat_map(|e| &e.questions)
            .filter(|q| q.selected)
            .flat_map(|q| q.outcomes.iter().map(|o| o.token_id.clone()))
            .collect()
    }

    pub fn select_selected_count(&self) -> usize {
        self.select_events.iter().flat_map(|e| &e.questions).filter(|q| q.selected).count()
    }

    // ── Market events ───────────────────────────────────────

    pub fn on_market_event(&mut self, event: &MarketEvent) {
        self.event_count += 1;
        let now = Utc::now();
        match event {
            MarketEvent::QuoteUpdate(q) => {
                let key = q.symbol.base.clone();
                let display = self.registry.display_name(&key);
                let e = self.markets.entry(key).or_insert(MarketState {
                    symbol: display, bid: Decimal::ZERO, ask: Decimal::ZERO,
                    last_price: Decimal::ZERO, trade_count: 0, updated_at: now,
                });
                e.bid = q.bid_price;
                e.ask = q.ask_price;
                e.updated_at = now;
            }
            MarketEvent::Trade(t) => {
                let key = t.symbol.base.clone();
                let display = self.registry.display_name(&key);
                let e = self.markets.entry(key).or_insert(MarketState {
                    symbol: display, bid: Decimal::ZERO, ask: Decimal::ZERO,
                    last_price: Decimal::ZERO, trade_count: 0, updated_at: now,
                });
                e.last_price = t.price;
                e.trade_count += 1;
                e.updated_at = now;
            }
        }
    }

    pub fn on_exec_event(&mut self, event: ExecEvent) {
        match event {
            ExecEvent::OrderPlaced { order_id, token_id, side, price, size } => {
                self.orders.push(OrderState {
                    order_id, token_id, side, price, size,
                    filled: Decimal::ZERO, status: "LIVE".into(), timestamp: Utc::now(),
                });
            }
            ExecEvent::OrderUpdate { order_id, size_matched, status } => {
                if let Some(o) = self.orders.iter_mut().find(|o| o.order_id == order_id) {
                    o.filled = size_matched; o.status = status;
                }
            }
            ExecEvent::OrderCancelled { order_id } => {
                if let Some(o) = self.orders.iter_mut().find(|o| o.order_id == order_id) {
                    o.status = "CANCELLED".into();
                }
            }
            ExecEvent::Fill { trade_id, token_id, side, price, size, status } => {
                self.fills.push_front(FillEntry { trade_id, token_id, side, price, size, status, timestamp: Utc::now() });
                if self.fills.len() > MAX_LOG_ENTRIES { self.fills.pop_back(); }
            }
            ExecEvent::HeartbeatOk => { self.heartbeat_ok = true; self.last_heartbeat = Some(Utc::now()); }
            ExecEvent::HeartbeatFailed { reason } => {
                self.heartbeat_ok = false;
                self.push_log(LogLevel::Error, format!("heartbeat failed: {reason}"));
            }
            ExecEvent::Log { level, message } => { self.push_log(level, message); }
        }
    }

    pub fn push_log(&mut self, level: LogLevel, message: String) {
        self.log.push_front(LogEntry { timestamp: Utc::now(), level, message });
        if self.log.len() > MAX_LOG_ENTRIES { self.log.pop_back(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_events() -> Vec<SelectableEvent> {
        vec![
            SelectableEvent {
                title: "BTC Price".into(),
                questions: vec![
                    SelectableQuestion {
                        question: "BTC above 100k?".into(),
                        outcomes: vec![
                            OutcomeToken { label: "Yes".into(), token_id: "tok_yes_1".into() },
                            OutcomeToken { label: "No".into(), token_id: "tok_no_1".into() },
                        ],
                        selected: false,
                    },
                    SelectableQuestion {
                        question: "BTC above 50k?".into(),
                        outcomes: vec![
                            OutcomeToken { label: "Yes".into(), token_id: "tok_yes_2".into() },
                            OutcomeToken { label: "No".into(), token_id: "tok_no_2".into() },
                        ],
                        selected: false,
                    },
                ],
                expanded: false,
            },
            SelectableEvent {
                title: "ETH Price".into(),
                questions: vec![SelectableQuestion {
                    question: "ETH above 5k?".into(),
                    outcomes: vec![
                        OutcomeToken { label: "Up".into(), token_id: "tok_eth_up".into() },
                        OutcomeToken { label: "Down".into(), token_id: "tok_eth_down".into() },
                    ],
                    selected: false,
                }],
                expanded: true,
            },
        ]
    }

    #[test]
    fn test_set_select_events_registers_tokens() {
        let mut state = TuiState::new();
        state.set_select_events(make_events(), &[]);

        assert_eq!(state.registry.short_name("tok_yes_1"), "BTC above 100k?");
        assert_eq!(state.registry.outcome("tok_yes_1"), "Yes");
        assert_eq!(state.registry.outcome("tok_no_1"), "No");
        assert_eq!(state.registry.short_name("tok_eth_up"), "ETH above 5k?");
    }

    #[test]
    fn test_set_select_events_marks_current_ids() {
        let mut state = TuiState::new();
        state.set_select_events(make_events(), &["tok_yes_2".into(), "tok_no_2".into()]);

        assert!(!state.select_events[0].questions[0].selected); // BTC 100k not selected
        assert!(state.select_events[0].questions[1].selected);  // BTC 50k selected
        assert!(!state.select_events[1].questions[0].selected); // ETH not selected
    }

    #[test]
    fn test_visible_rows_collapsed() {
        let mut state = TuiState::new();
        state.set_select_events(make_events(), &[]);

        let rows = state.select_visible_rows();
        // Event 0 collapsed, Event 1 expanded with 1 question
        assert_eq!(rows.len(), 3); // Event0, Event1, Question(1,0)
    }

    #[test]
    fn test_toggle_expands_event() {
        let mut state = TuiState::new();
        state.set_select_events(make_events(), &[]);

        // Cursor at event 0 (collapsed)
        state.select_cursor = 0;
        state.select_toggle();

        assert!(state.select_events[0].expanded);
        let rows = state.select_visible_rows();
        // Both events visible, event 0 has 2 questions, event 1 has 1
        assert_eq!(rows.len(), 5); // E0, Q(0,0), Q(0,1), E1, Q(1,0)
    }

    #[test]
    fn test_toggle_selects_question() {
        let mut state = TuiState::new();
        state.set_select_events(make_events(), &[]);

        // Expand event 0
        state.select_cursor = 0;
        state.select_toggle();

        // Move to first question and toggle
        state.select_cursor = 1; // Q(0,0)
        state.select_toggle();

        assert!(state.select_events[0].questions[0].selected);
        assert!(state.select_dirty);
    }

    #[test]
    fn test_selected_ids() {
        let mut state = TuiState::new();
        state.set_select_events(make_events(), &["tok_yes_1".into(), "tok_no_1".into()]);

        let ids = state.select_selected_ids();
        assert_eq!(ids, vec!["tok_yes_1", "tok_no_1"]);
    }

    #[test]
    fn test_select_all() {
        let mut state = TuiState::new();
        state.set_select_events(make_events(), &[]);

        state.select_all();
        assert_eq!(state.select_selected_count(), 3); // 3 questions total

        state.select_all(); // toggle off
        assert_eq!(state.select_selected_count(), 0);
    }

    #[test]
    fn test_config_overview_navigation() {
        let mut state = TuiState::new();
        assert_eq!(state.config_cursor, 0);

        state.config_overview_down();
        assert_eq!(state.config_cursor, 1);

        state.config_overview_up();
        assert_eq!(state.config_cursor, 0);

        // Can't go below 0
        state.config_overview_up();
        assert_eq!(state.config_cursor, 0);
    }

    #[test]
    fn test_tab_navigation() {
        let mut state = TuiState::new();
        assert_eq!(state.active_tab, Tab::Markets);

        state.next_tab();
        assert_eq!(state.active_tab, Tab::Orders);

        state.prev_tab();
        assert_eq!(state.active_tab, Tab::Markets);

        // Wraps around
        state.prev_tab();
        assert_eq!(state.active_tab, Tab::Config);
    }

    #[test]
    fn test_token_registry_display() {
        let mut reg = TokenRegistry::default();
        reg.register("tok1", "Will BTC hit 100k?", "Yes");

        assert_eq!(reg.display_name("tok1"), "Will BTC hit 100k? (Yes)");
        assert_eq!(reg.short_name("tok1"), "Will BTC hit 100k?");
        assert_eq!(reg.outcome("tok1"), "Yes");

        // Unknown token falls back to truncated ID
        assert_eq!(reg.outcome("unknown"), "?");
        assert!(reg.short_name("very_long_token_id_here").contains("…"));
    }

    #[test]
    fn test_scroll_tracking() {
        let mut state = TuiState::new();
        state.select_view_height = 3;

        let events: Vec<SelectableEvent> = (0..10).map(|i| SelectableEvent {
            title: format!("Event {i}"),
            questions: vec![SelectableQuestion {
                question: format!("Q{i}"),
                outcomes: vec![OutcomeToken { label: "Yes".into(), token_id: format!("t{i}") }],
                selected: false,
            }],
            expanded: false,
        }).collect();
        state.set_select_events(events, &[]);

        // Move down past visible area
        for _ in 0..5 {
            state.select_move_down();
        }
        assert_eq!(state.select_cursor, 5);
        assert!(state.select_scroll > 0); // scrolled
        assert!(state.select_cursor < state.select_scroll + state.select_view_height);
    }
}
