mod render;
mod state;

pub use state::{
    ExecEvent, LogLevel, OrderForm, OutcomeToken, SelectableEvent, SelectableQuestion, TuiAction,
    TuiState,
};

use std::io;
use std::time::Duration;

use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use glitch_core::MarketEvent;
use ratatui::prelude::*;
use tokio::sync::{broadcast, mpsc};

use state::{ConfigView, Tab};

pub fn init() -> io::Result<(Terminal<CrosstermBackend<io::Stdout>>, TuiState)> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let terminal = Terminal::new(CrosstermBackend::new(stdout))?;
    let state = TuiState::new();
    Ok((terminal, state))
}

pub fn teardown(mut terminal: Terminal<CrosstermBackend<io::Stdout>>) -> io::Result<()> {
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    Ok(())
}

pub async fn run(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    state: &mut TuiState,
    mut market_rx: broadcast::Receiver<MarketEvent>,
    mut exec_rx: mpsc::UnboundedReceiver<ExecEvent>,
) -> io::Result<Option<TuiAction>> {
    loop {
        if event::poll(Duration::from_millis(50))? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    if let Some(action) = handle_key(state, key.code) {
                        return Ok(Some(action));
                    }
                    if key.code == KeyCode::Char('q') && state.config_view == ConfigView::Overview {
                        return Ok(None);
                    }
                }
            }
        }

        // Drain market events
        loop {
            match market_rx.try_recv() {
                Ok(ev) => state.on_market_event(&ev),
                Err(broadcast::error::TryRecvError::Empty) => break,
                Err(broadcast::error::TryRecvError::Lagged(n)) => state.events_dropped += n,
                Err(broadcast::error::TryRecvError::Closed) => break,
            }
        }

        // Drain execution events
        loop {
            match exec_rx.try_recv() {
                Ok(ev) => state.on_exec_event(ev),
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(mpsc::error::TryRecvError::Disconnected) => break,
            }
        }

        terminal.draw(|f| render::render(f, &mut *state))?;
    }
}

fn handle_key(state: &mut TuiState, code: KeyCode) -> Option<TuiAction> {
    // Order form overlay (highest priority)
    if state.order_form.is_some() {
        match code {
            KeyCode::Esc => state.close_order_form(),
            KeyCode::Tab => {
                if let Some(ref mut form) = state.order_form {
                    form.active_field = form.active_field.next();
                }
            }
            KeyCode::BackTab => {
                if let Some(ref mut form) = state.order_form {
                    form.active_field = form.active_field.prev();
                }
            }
            KeyCode::Char(' ') => {
                if let Some(ref mut form) = state.order_form {
                    if form.active_field == state::OrderFormField::Side {
                        form.toggle_side();
                    }
                }
            }
            KeyCode::Char(c) => {
                if let Some(ref mut form) = state.order_form {
                    form.type_char(c);
                }
            }
            KeyCode::Backspace => {
                if let Some(ref mut form) = state.order_form {
                    form.backspace();
                }
            }
            KeyCode::Enter => {
                let result = state.order_form.as_ref().and_then(|form| {
                    match form.validate() {
                        Ok((price, size)) => Some(TuiAction::PlaceOrder {
                            token_id: form.token_id.clone(),
                            side: form.side,
                            price,
                            size,
                        }),
                        Err(_) => None,
                    }
                });
                if let Some(ref mut form) = state.order_form {
                    match form.validate() {
                        Ok(_) => {
                            state.order_form = None;
                            return result;
                        }
                        Err(e) => form.error = Some(e),
                    }
                }
            }
            _ => {}
        }
        return None;
    }

    // Market selector sub-screen
    if state.active_tab == Tab::Config && state.config_view == ConfigView::MarketSelect {
        match code {
            KeyCode::Esc | KeyCode::Backspace => state.select_back(),
            KeyCode::Up | KeyCode::Char('k') => state.select_move_up(),
            KeyCode::Down | KeyCode::Char('j') => state.select_move_down(),
            KeyCode::Char(' ') => {
                let new_ids = state.select_toggle();
                if !new_ids.is_empty() {
                    return Some(TuiAction::SubscribeMarkets(new_ids));
                }
            }
            KeyCode::Char('a') => state.select_all(),
            KeyCode::Enter if state.select_dirty => {
                let ids = state.select_selected_ids();
                state.select_dirty = false;
                state.select_back();
                return Some(TuiAction::ConfigSaved(ids));
            }
            _ => {}
        }
        return None;
    }

    // Config overview
    if state.active_tab == Tab::Config {
        match code {
            KeyCode::Up | KeyCode::Char('k') => state.config_overview_up(),
            KeyCode::Down | KeyCode::Char('j') => state.config_overview_down(),
            KeyCode::Enter => state.config_overview_enter(),
            KeyCode::Tab => state.next_tab(),
            KeyCode::BackTab => state.prev_tab(),
            _ => {}
        }
        return None;
    }

    // Markets tab with cursor navigation
    if state.active_tab == Tab::Markets {
        match code {
            KeyCode::Char('q') => return None, // handled by caller
            KeyCode::Up | KeyCode::Char('k') => state.market_move_up(),
            KeyCode::Down | KeyCode::Char('j') => state.market_move_down(),
            KeyCode::Char('o') | KeyCode::Enter => state.open_order_form(),
            KeyCode::Tab => state.next_tab(),
            KeyCode::BackTab => state.prev_tab(),
            _ => {}
        }
        return None;
    }

    // All other tabs
    match code {
        KeyCode::Tab => state.next_tab(),
        KeyCode::BackTab => state.prev_tab(),
        _ => {}
    }
    None
}

pub fn dummy_exec_channel() -> (mpsc::UnboundedSender<ExecEvent>, mpsc::UnboundedReceiver<ExecEvent>) {
    mpsc::unbounded_channel()
}
