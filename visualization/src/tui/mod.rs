mod render;
mod state;

pub use state::{ExecEvent, LogLevel, Phase, SelectableMarket, TuiState};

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

/// Action returned from the TUI main loop to the caller.
pub enum TuiAction {
    /// User confirmed market selection — caller should start the feed with these token IDs.
    StartFeed(Vec<String>),
    /// User quit during selection.
    Quit,
}

/// Run the TUI. Returns selected token IDs when user confirms, or None if quit.
///
/// The caller provides:
/// - `state`: pre-populated with available markets (or loading)
/// - `market_rx`: broadcast receiver for market events (connected after selection)
/// - `exec_rx`: execution events channel
///
/// Flow:
/// 1. Selection phase: user browses/selects markets, presses Enter
/// 2. `run` returns `TuiAction::StartFeed(ids)` — caller starts the WS feed
/// 3. Caller calls `run_feed_loop` with the active channels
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

/// Run the selection phase. Returns when user presses Enter or q.
pub fn run_select(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    state: &mut TuiState,
) -> io::Result<TuiAction> {
    loop {
        terminal.draw(|f| render::render(f, state))?;

        if event::poll(Duration::from_millis(50))? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    match key.code {
                        KeyCode::Char('q') | KeyCode::Esc => return Ok(TuiAction::Quit),
                        KeyCode::Up | KeyCode::Char('k') => state.select_move_up(),
                        KeyCode::Down | KeyCode::Char('j') => state.select_move_down(),
                        KeyCode::Char(' ') => state.select_toggle(),
                        KeyCode::Char('a') => state.select_all(),
                        KeyCode::Enter => {
                            let ids = state.selected_token_ids();
                            if !ids.is_empty() {
                                return Ok(TuiAction::StartFeed(ids));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

/// Run the main feed/execution monitoring loop.
pub async fn run_feed_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    state: &mut TuiState,
    mut market_rx: broadcast::Receiver<MarketEvent>,
    mut exec_rx: mpsc::UnboundedReceiver<ExecEvent>,
) -> io::Result<()> {
    state.start_running();

    loop {
        if event::poll(Duration::from_millis(50))? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    match key.code {
                        KeyCode::Char('q') => break,
                        KeyCode::Tab => state.next_tab(),
                        KeyCode::BackTab => state.prev_tab(),
                        _ => {}
                    }
                }
            }
        }

        // Drain market events
        loop {
            match market_rx.try_recv() {
                Ok(event) => state.on_market_event(&event),
                Err(broadcast::error::TryRecvError::Empty) => break,
                Err(broadcast::error::TryRecvError::Lagged(n)) => {
                    state.events_dropped += n;
                }
                Err(broadcast::error::TryRecvError::Closed) => break,
            }
        }

        // Drain execution events
        loop {
            match exec_rx.try_recv() {
                Ok(event) => state.on_exec_event(event),
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(mpsc::error::TryRecvError::Disconnected) => break,
            }
        }

        terminal.draw(|f| render::render(f, state))?;
    }

    Ok(())
}

/// Create a no-op exec channel for when there's no execution layer running.
pub fn dummy_exec_channel() -> (mpsc::UnboundedSender<ExecEvent>, mpsc::UnboundedReceiver<ExecEvent>) {
    mpsc::unbounded_channel()
}
