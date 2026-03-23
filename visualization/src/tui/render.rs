use glitch_core::Side;
use ratatui::prelude::*;
use ratatui::widgets::*;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

use super::state::*;

pub fn render(f: &mut Frame, state: &mut TuiState) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(1), Constraint::Length(1)])
        .split(f.area());

    render_tabs(f, chunks[0], state);

    match state.active_tab {
        Tab::Markets => render_markets(f, chunks[1], state),
        Tab::Orders => render_orders(f, chunks[1], state),
        Tab::Fills => render_fills(f, chunks[1], state),
        Tab::Log => render_log(f, chunks[1], state),
        Tab::Config => match state.config_view {
            ConfigView::Overview => render_config_overview(f, chunks[1], state),
            ConfigView::MarketSelect => render_market_select(f, chunks[1], state),
        },
    }

    render_status(f, chunks[2], state);

    // Order form overlay
    if let Some(ref form) = state.order_form {
        render_order_form(f, f.area(), form);
    }
}

fn render_tabs(f: &mut Frame, area: Rect, state: &TuiState) {
    let titles: Vec<Line> = Tab::ALL.iter().map(|t| {
        let mut style = if *t == state.active_tab {
            Style::default().fg(Color::Cyan).bold()
        } else {
            Style::default().fg(Color::DarkGray)
        };
        if *t == Tab::Config && state.select_dirty {
            style = style.fg(Color::Yellow);
        }
        Line::from(t.label()).style(style)
    }).collect();

    let tabs = Tabs::new(titles)
        .block(Block::default().borders(Borders::ALL).title(" Glitch "))
        .highlight_style(Style::default().fg(Color::Cyan))
        .divider("│");
    f.render_widget(tabs, area);
}

// ── Config overview ─────────────────────────────────────────

fn render_config_overview(f: &mut Frame, area: Rect, state: &TuiState) {
    let items: Vec<ListItem> = ConfigItem::ALL.iter().enumerate().map(|(i, item)| {
        let is_cursor = i == state.config_cursor;
        let value = match item {
            ConfigItem::LogLevel => state.config_values.log_level.clone(),
            ConfigItem::PrometheusPort => state.config_values.prometheus_port.to_string(),
            ConfigItem::OutputDir => state.config_values.output_dir.clone(),
            ConfigItem::Tags => state.config_values.tags.join(", "),
            ConfigItem::AutoFetchLimit => state.config_values.auto_fetch_limit.to_string(),
            ConfigItem::MarketSelection => {
                format!("{} markets selected  →", state.config_values.selected_market_count)
            }
        };

        let style = if is_cursor {
            Style::default().fg(Color::Cyan).bold()
        } else {
            Style::default()
        };

        let prefix = if is_cursor { "▸ " } else { "  " };
        ListItem::new(format!("{prefix}{:<20} {value}", item.label())).style(style)
    }).collect();

    let list = List::new(items)
        .block(Block::default().borders(Borders::ALL).title(" Config "));
    f.render_widget(list, area);
}

// ── Market selector (scrollable) ────────────────────────────

fn render_market_select(f: &mut Frame, area: Rect, state: &mut TuiState) {
    let inner = Block::default().borders(Borders::ALL).title(format!(
        " Market Selection — {} selected{} ",
        state.select_selected_count(),
        if state.select_dirty { " (unsaved)" } else { "" },
    ));
    let inner_area = inner.inner(area);
    f.render_widget(inner, area);

    if state.select_loading {
        f.render_widget(
            Paragraph::new("  Fetching markets...").style(Style::default().fg(Color::Yellow)),
            inner_area,
        );
        return;
    }
    if let Some(ref err) = state.select_error {
        f.render_widget(
            Paragraph::new(format!("  Error: {err}")).style(Style::default().fg(Color::Red)),
            inner_area,
        );
        return;
    }

    let visible_height = inner_area.height as usize;
    state.select_view_height = visible_height;
    let rows = state.select_visible_rows();

    // Compute scroll window
    let scroll = state.select_scroll;
    let end = (scroll + visible_height).min(rows.len());

    let items: Vec<ListItem> = rows[scroll..end].iter().enumerate().map(|(vi, row)| {
        let abs_idx = scroll + vi;
        let is_cursor = abs_idx == state.select_cursor;

        match row {
            SelectRow::Event(ei) => {
                let event = &state.select_events[*ei];
                let arrow = if event.expanded { "▼" } else { "▶" };
                let n_sel = event.questions.iter().filter(|q| q.selected).count();
                let n_tot = event.questions.len();
                let style = if is_cursor {
                    Style::default().fg(Color::Cyan).bold()
                } else {
                    Style::default().fg(Color::White).bold()
                };
                ListItem::new(format!(
                    " {arrow} {title} ({n_sel}/{n_tot})",
                    title = truncate(&event.title, 60),
                )).style(style)
            }
            SelectRow::Question(ei, qi) => {
                let q = &state.select_events[*ei].questions[*qi];
                let marker = if q.selected { "[x]" } else { "[ ]" };
                let outcomes: String = q.outcomes.iter()
                    .map(|o| o.label.as_str()).collect::<Vec<_>>().join("/");
                let style = if is_cursor {
                    Style::default().fg(Color::Cyan)
                } else if q.selected {
                    Style::default().fg(Color::Green)
                } else {
                    Style::default().fg(Color::DarkGray)
                };
                ListItem::new(format!(
                    "     {marker} {question}  [{outcomes}]",
                    question = truncate(&q.question, 50),
                )).style(style)
            }
        }
    }).collect();

    let list = List::new(items);
    f.render_widget(list, inner_area);
}

// ── Markets tab ─────────────────────────────────────────────

fn render_markets(f: &mut Frame, area: Rect, state: &TuiState) {
    let keys = state.sorted_market_keys();

    let header = Row::new(vec!["", "Market", "Outcome", "Bid", "Ask", "Spread", "Last", "Trades"])
        .style(Style::default().bold()).bottom_margin(1);

    let table_rows: Vec<Row> = keys.iter().enumerate().map(|(i, token_id)| {
        let m = &state.markets[token_id];
        let spread = m.ask - m.bid;
        let sc = if spread > Decimal::new(10, 2) { Color::Red }
                 else if spread > Decimal::new(5, 2) { Color::Yellow }
                 else { Color::Green };
        let cursor = if i == state.market_cursor { "▸" } else { " " };
        let row_style = if i == state.market_cursor {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default()
        };
        Row::new(vec![
            Cell::from(cursor),
            Cell::from(truncate(&state.registry.short_name(token_id), 28)),
            Cell::from(state.registry.outcome(token_id)),
            Cell::from(fmt_price(m.bid)),
            Cell::from(fmt_price(m.ask)),
            Cell::from(fmt_price(spread)).style(Style::default().fg(sc)),
            Cell::from(fmt_price(m.last_price)),
            Cell::from(m.trade_count.to_string()),
        ]).style(row_style)
    }).collect();

    let table = Table::new(table_rows, [
        Constraint::Length(2), Constraint::Length(30), Constraint::Length(6),
        Constraint::Length(8), Constraint::Length(8), Constraint::Length(8),
        Constraint::Length(8), Constraint::Length(7),
    ]).header(header).block(Block::default().borders(Borders::ALL).title(" Markets (o: order) "));
    f.render_widget(table, area);
}

fn render_orders(f: &mut Frame, area: Rect, state: &TuiState) {
    let header = Row::new(vec!["Market", "Outcome", "Side", "Price", "Size", "Filled", "Status"])
        .style(Style::default().bold()).bottom_margin(1);

    let table_rows: Vec<Row> = state.orders.iter().rev().map(|o| {
        let sc = match o.side { Side::Buy => Color::Green, Side::Sell => Color::Red };
        let stc = match o.status.as_str() { "LIVE" => Color::Green, "CANCELLED" => Color::DarkGray, "MATCHED" => Color::Cyan, _ => Color::Yellow };
        Row::new(vec![
            Cell::from(truncate(&state.registry.short_name(&o.token_id), 24)),
            Cell::from(state.registry.outcome(&o.token_id)),
            Cell::from(format!("{:?}", o.side)).style(Style::default().fg(sc)),
            Cell::from(fmt_price(o.price)), Cell::from(fmt_price(o.size)),
            Cell::from(fmt_price(o.filled)),
            Cell::from(o.status.clone()).style(Style::default().fg(stc)),
        ])
    }).collect();

    let table = Table::new(table_rows, [
        Constraint::Length(26), Constraint::Length(6), Constraint::Length(6),
        Constraint::Length(10), Constraint::Length(10), Constraint::Length(10), Constraint::Length(12),
    ]).header(header).block(Block::default().borders(Borders::ALL).title(" Open Orders "));
    f.render_widget(table, area);
}

fn render_fills(f: &mut Frame, area: Rect, state: &TuiState) {
    let header = Row::new(vec!["Time", "Market", "Outcome", "Side", "Price", "Size", "Status"])
        .style(Style::default().bold()).bottom_margin(1);

    let table_rows: Vec<Row> = state.fills.iter().map(|fill| {
        let sc = if fill.side == "BUY" { Color::Green } else { Color::Red };
        let stc = match fill.status.as_str() { "CONFIRMED" => Color::Green, "FAILED" => Color::Red, "MATCHED" => Color::Cyan, _ => Color::Yellow };
        Row::new(vec![
            Cell::from(fill.timestamp.format("%H:%M:%S").to_string()),
            Cell::from(truncate(&state.registry.short_name(&fill.token_id), 24)),
            Cell::from(state.registry.outcome(&fill.token_id)),
            Cell::from(fill.side.clone()).style(Style::default().fg(sc)),
            Cell::from(fmt_price(fill.price)), Cell::from(fmt_price(fill.size)),
            Cell::from(fill.status.clone()).style(Style::default().fg(stc)),
        ])
    }).collect();

    let table = Table::new(table_rows, [
        Constraint::Length(10), Constraint::Length(26), Constraint::Length(6), Constraint::Length(6),
        Constraint::Length(10), Constraint::Length(10), Constraint::Length(12),
    ]).header(header).block(Block::default().borders(Borders::ALL).title(" Fills "));
    f.render_widget(table, area);
}

fn render_log(f: &mut Frame, area: Rect, state: &TuiState) {
    let items: Vec<ListItem> = state.log.iter().map(|entry| {
        let (pfx, c) = match entry.level { LogLevel::Info => ("INFO", Color::Blue), LogLevel::Warn => ("WARN", Color::Yellow), LogLevel::Error => ("ERR ", Color::Red) };
        let time = entry.timestamp.format("%H:%M:%S");
        ListItem::new(Line::from(vec![
            Span::styled(format!("{time} "), Style::default().fg(Color::DarkGray)),
            Span::styled(format!("{pfx} "), Style::default().fg(c).bold()),
            Span::raw(&entry.message),
        ]))
    }).collect();
    let list = List::new(items).block(Block::default().borders(Borders::ALL).title(" Log "));
    f.render_widget(list, area);
}

fn render_status(f: &mut Frame, area: Rect, state: &TuiState) {
    let hb = if state.heartbeat_ok {
        Span::styled("♥ OK", Style::default().fg(Color::Green))
    } else {
        Span::styled("♥ --", Style::default().fg(Color::DarkGray))
    };
    let active = state.orders.iter().filter(|o| o.status == "LIVE").count();

    let help = if state.order_form.is_some() {
        "Tab:field Space:side ←:erase Enter:submit Esc:cancel"
    } else {
        match (state.active_tab, state.config_view) {
            (Tab::Config, ConfigView::MarketSelect) => "↑↓:nav Space:toggle a:all Enter:save Esc:back",
            (Tab::Config, ConfigView::Overview) => "↑↓:nav Enter:open q:quit Tab:switch",
            (Tab::Markets, _) => "↑↓:nav o:order q:quit Tab:switch",
            _ => "q:quit Tab:switch",
        }
    };

    let line = Line::from(vec![
        Span::raw(" "), hb,
        Span::styled(format!(
            " │ {} markets │ {} orders │ {} fills │ {} events │ {help}",
            state.markets.len(), active, state.fills.len(), state.event_count,
        ), Style::default().fg(Color::DarkGray)),
    ]);
    f.render_widget(Paragraph::new(line), area);
}

fn render_order_form(f: &mut Frame, area: Rect, form: &OrderForm) {
    // Center a popup
    let w = 50.min(area.width.saturating_sub(4));
    let h = 12.min(area.height.saturating_sub(4));
    let x = (area.width - w) / 2 + area.x;
    let y = (area.height - h) / 2 + area.y;
    let popup = Rect::new(x, y, w, h);

    f.render_widget(Clear, popup);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan))
        .title(format!(" Order: {} ({}) ", truncate(&form.market_name, 20), form.outcome));

    let inner = block.inner(popup);
    f.render_widget(block, popup);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // side
            Constraint::Length(1), // spacer
            Constraint::Length(1), // price
            Constraint::Length(1), // spacer
            Constraint::Length(1), // size
            Constraint::Length(1), // spacer
            Constraint::Length(1), // error or submit hint
        ])
        .split(inner);

    let side_style = if form.active_field == OrderFormField::Side {
        Style::default().fg(Color::Cyan).bold()
    } else {
        Style::default()
    };
    let (buy_style, sell_style) = match form.side {
        Side::Buy => (Style::default().fg(Color::Green).bold(), Style::default().fg(Color::DarkGray)),
        Side::Sell => (Style::default().fg(Color::DarkGray), Style::default().fg(Color::Red).bold()),
    };
    let side_line = Line::from(vec![
        Span::styled("  Side:  ", side_style),
        Span::styled("BUY", buy_style),
        Span::raw("  ◀▶  "),
        Span::styled("SELL", sell_style),
    ]);
    f.render_widget(Paragraph::new(side_line), rows[0]);

    let price_style = if form.active_field == OrderFormField::Price {
        Style::default().fg(Color::Cyan).bold()
    } else {
        Style::default()
    };
    let cursor = if form.active_field == OrderFormField::Price { "▏" } else { "" };
    f.render_widget(
        Paragraph::new(format!("  Price: {}{cursor}", form.price_input)).style(price_style),
        rows[2],
    );

    let size_style = if form.active_field == OrderFormField::Size {
        Style::default().fg(Color::Cyan).bold()
    } else {
        Style::default()
    };
    let cursor = if form.active_field == OrderFormField::Size { "▏" } else { "" };
    f.render_widget(
        Paragraph::new(format!("  Size:  {}{cursor}", form.size_input)).style(size_style),
        rows[4],
    );

    if let Some(ref err) = form.error {
        f.render_widget(
            Paragraph::new(format!("  {err}")).style(Style::default().fg(Color::Red)),
            rows[6],
        );
    } else {
        f.render_widget(
            Paragraph::new("  Enter to submit, Esc to cancel").style(Style::default().fg(Color::DarkGray)),
            rows[6],
        );
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max { s.to_string() } else { format!("{}…", &s[..max - 1]) }
}

fn fmt_price(d: Decimal) -> String {
    if d.is_zero() { "-".into() } else { format!("{:.4}", d.to_f64().unwrap_or(0.0)) }
}
