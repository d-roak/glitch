use ratatui::prelude::*;
use ratatui::widgets::*;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

use super::state::*;

pub fn render(f: &mut Frame, state: &TuiState) {
    match state.phase {
        Phase::Select => render_select(f, state),
        Phase::Running => render_running(f, state),
    }
}

// ── Selection phase ─────────────────────────────────────────

fn render_select(f: &mut Frame, state: &TuiState) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // title
            Constraint::Min(1),   // market list
            Constraint::Length(1), // help
        ])
        .split(f.area());

    let title = Paragraph::new(" Select Markets ")
        .style(Style::default().fg(Color::Cyan).bold())
        .block(Block::default().borders(Borders::ALL));
    f.render_widget(title, chunks[0]);

    if state.select_loading {
        let loading = Paragraph::new("  Fetching markets from Polymarket...")
            .style(Style::default().fg(Color::Yellow))
            .block(Block::default().borders(Borders::ALL));
        f.render_widget(loading, chunks[1]);
    } else if let Some(ref err) = state.select_error {
        let error = Paragraph::new(format!("  Error: {err}"))
            .style(Style::default().fg(Color::Red))
            .block(Block::default().borders(Borders::ALL).title(" Error "));
        f.render_widget(error, chunks[1]);
    } else {
        let items: Vec<ListItem> = state
            .available_markets
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let marker = if m.selected { "[x]" } else { "[ ]" };
                let style = if i == state.select_cursor {
                    Style::default().fg(Color::Cyan).bold()
                } else if m.selected {
                    Style::default().fg(Color::Green)
                } else {
                    Style::default()
                };

                let text = format!(
                    " {marker} {title} — {question} ({n} tokens)",
                    title = truncate(&m.event_title, 30),
                    question = truncate(&m.question, 40),
                    n = m.token_ids.len(),
                );
                ListItem::new(text).style(style)
            })
            .collect();

        let list = List::new(items).block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(
                    " {} markets ({} selected) ",
                    state.available_markets.len(),
                    state.selected_count()
                )),
        );
        f.render_widget(list, chunks[1]);
    }

    let help = Paragraph::new(
        " ↑/↓:navigate  Space:toggle  a:select all  Enter:start  q:quit",
    )
    .style(Style::default().fg(Color::DarkGray));
    f.render_widget(help, chunks[2]);
}

// ── Running phase ───────────────────────────────────────────

fn render_running(f: &mut Frame, state: &TuiState) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // tabs
            Constraint::Min(1),   // content
            Constraint::Length(1), // status bar
        ])
        .split(f.area());

    render_tabs(f, chunks[0], state);

    match state.active_tab {
        Tab::Markets => render_markets(f, chunks[1], state),
        Tab::Orders => render_orders(f, chunks[1], state),
        Tab::Fills => render_fills(f, chunks[1], state),
        Tab::Log => render_log(f, chunks[1], state),
    }

    render_status(f, chunks[2], state);
}

fn render_tabs(f: &mut Frame, area: Rect, state: &TuiState) {
    let titles: Vec<Line> = Tab::ALL
        .iter()
        .map(|t| {
            let style = if *t == state.active_tab {
                Style::default().fg(Color::Cyan).bold()
            } else {
                Style::default().fg(Color::DarkGray)
            };
            Line::from(t.label()).style(style)
        })
        .collect();

    let tabs = Tabs::new(titles)
        .block(Block::default().borders(Borders::ALL).title(" Glitch "))
        .highlight_style(Style::default().fg(Color::Cyan))
        .divider("│");

    f.render_widget(tabs, area);
}

fn render_markets(f: &mut Frame, area: Rect, state: &TuiState) {
    let mut rows: Vec<&MarketState> = state.markets.values().collect();
    rows.sort_by(|a, b| a.symbol.cmp(&b.symbol));

    let header = Row::new(vec!["Symbol", "Bid", "Ask", "Spread", "Last", "Trades"])
        .style(Style::default().bold())
        .bottom_margin(1);

    let table_rows: Vec<Row> = rows
        .iter()
        .map(|m| {
            let spread = m.ask - m.bid;
            let spread_color = if spread > Decimal::new(10, 2) {
                Color::Red
            } else if spread > Decimal::new(5, 2) {
                Color::Yellow
            } else {
                Color::Green
            };

            Row::new(vec![
                Cell::from(truncate(&m.symbol, 24)),
                Cell::from(fmt_price(m.bid)),
                Cell::from(fmt_price(m.ask)),
                Cell::from(fmt_price(spread)).style(Style::default().fg(spread_color)),
                Cell::from(fmt_price(m.last_price)),
                Cell::from(m.trade_count.to_string()),
            ])
        })
        .collect();

    let table = Table::new(
        table_rows,
        [
            Constraint::Length(26),
            Constraint::Length(10),
            Constraint::Length(10),
            Constraint::Length(10),
            Constraint::Length(10),
            Constraint::Length(8),
        ],
    )
    .header(header)
    .block(Block::default().borders(Borders::ALL).title(" Markets "));

    f.render_widget(table, area);
}

fn render_orders(f: &mut Frame, area: Rect, state: &TuiState) {
    let header = Row::new(vec!["ID", "Token", "Side", "Price", "Size", "Filled", "Status"])
        .style(Style::default().bold())
        .bottom_margin(1);

    let table_rows: Vec<Row> = state
        .orders
        .iter()
        .rev()
        .map(|o| {
            let side_color = match o.side {
                glitch_core::Side::Buy => Color::Green,
                glitch_core::Side::Sell => Color::Red,
            };
            let status_color = match o.status.as_str() {
                "LIVE" => Color::Green,
                "CANCELLED" => Color::DarkGray,
                "MATCHED" => Color::Cyan,
                _ => Color::Yellow,
            };

            Row::new(vec![
                Cell::from(truncate(&o.order_id, 12)),
                Cell::from(truncate(&o.token_id, 16)),
                Cell::from(format!("{:?}", o.side)).style(Style::default().fg(side_color)),
                Cell::from(fmt_price(o.price)),
                Cell::from(fmt_price(o.size)),
                Cell::from(fmt_price(o.filled)),
                Cell::from(o.status.clone()).style(Style::default().fg(status_color)),
            ])
        })
        .collect();

    let table = Table::new(
        table_rows,
        [
            Constraint::Length(14),
            Constraint::Length(18),
            Constraint::Length(6),
            Constraint::Length(10),
            Constraint::Length(10),
            Constraint::Length(10),
            Constraint::Length(12),
        ],
    )
    .header(header)
    .block(Block::default().borders(Borders::ALL).title(" Open Orders "));

    f.render_widget(table, area);
}

fn render_fills(f: &mut Frame, area: Rect, state: &TuiState) {
    let header = Row::new(vec!["Time", "ID", "Token", "Side", "Price", "Size", "Status"])
        .style(Style::default().bold())
        .bottom_margin(1);

    let table_rows: Vec<Row> = state
        .fills
        .iter()
        .map(|fill| {
            let side_color = if fill.side == "BUY" { Color::Green } else { Color::Red };
            let status_color = match fill.status.as_str() {
                "CONFIRMED" => Color::Green,
                "FAILED" => Color::Red,
                "MATCHED" => Color::Cyan,
                _ => Color::Yellow,
            };

            Row::new(vec![
                Cell::from(fill.timestamp.format("%H:%M:%S").to_string()),
                Cell::from(truncate(&fill.trade_id, 12)),
                Cell::from(truncate(&fill.token_id, 16)),
                Cell::from(fill.side.clone()).style(Style::default().fg(side_color)),
                Cell::from(fmt_price(fill.price)),
                Cell::from(fmt_price(fill.size)),
                Cell::from(fill.status.clone()).style(Style::default().fg(status_color)),
            ])
        })
        .collect();

    let table = Table::new(
        table_rows,
        [
            Constraint::Length(10),
            Constraint::Length(14),
            Constraint::Length(18),
            Constraint::Length(6),
            Constraint::Length(10),
            Constraint::Length(10),
            Constraint::Length(12),
        ],
    )
    .header(header)
    .block(Block::default().borders(Borders::ALL).title(" Fills "));

    f.render_widget(table, area);
}

fn render_log(f: &mut Frame, area: Rect, state: &TuiState) {
    let items: Vec<ListItem> = state
        .log
        .iter()
        .map(|entry| {
            let (prefix, color) = match entry.level {
                LogLevel::Info => ("INFO", Color::Blue),
                LogLevel::Warn => ("WARN", Color::Yellow),
                LogLevel::Error => ("ERR ", Color::Red),
            };
            let time = entry.timestamp.format("%H:%M:%S");
            ListItem::new(Line::from(vec![
                Span::styled(format!("{time} "), Style::default().fg(Color::DarkGray)),
                Span::styled(format!("{prefix} "), Style::default().fg(color).bold()),
                Span::raw(&entry.message),
            ]))
        })
        .collect();

    let list = List::new(items)
        .block(Block::default().borders(Borders::ALL).title(" Log "));

    f.render_widget(list, area);
}

fn render_status(f: &mut Frame, area: Rect, state: &TuiState) {
    let heartbeat = if state.heartbeat_ok {
        Span::styled("♥ OK", Style::default().fg(Color::Green))
    } else {
        Span::styled("♥ --", Style::default().fg(Color::DarkGray))
    };

    let active_orders = state.orders.iter().filter(|o| o.status == "LIVE").count();

    let line = Line::from(vec![
        Span::raw(" "),
        heartbeat,
        Span::styled(
            format!(
                " │ {} markets │ {} orders │ {} fills │ {} events │ q:quit Tab:switch",
                state.markets.len(),
                active_orders,
                state.fills.len(),
                state.event_count,
            ),
            Style::default().fg(Color::DarkGray),
        ),
    ]);

    f.render_widget(Paragraph::new(line), area);
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        format!("{}…", &s[..max - 1])
    }
}

fn fmt_price(d: Decimal) -> String {
    if d.is_zero() {
        "-".into()
    } else {
        format!("{:.4}", d.to_f64().unwrap_or(0.0))
    }
}
