pub mod app;
pub mod events;
pub mod layout;
pub mod screens;
pub mod themes;
pub mod widgets;

use crate::api::client::WoltApiClient;
use crate::errors::{Result, WoltError};
use crossterm::{
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::io;
use std::time::Duration;

pub async fn run_tui(client: &WoltApiClient) -> Result<()> {
    enable_raw_mode()
        .map_err(|e| WoltError::Config(format!("Failed enabling terminal raw mode: {e}")))?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)
        .map_err(|e| WoltError::Config(format!("Failed entering alternate screen: {e}")))?;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)
        .map_err(|e| WoltError::Config(format!("Failed initializing terminal UI: {e}")))?;

    let mut app = app::App::new();
    app.bootstrap(client).await;

    let res = event_loop(&mut terminal, &mut app, client).await;

    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
    let _ = terminal.show_cursor();

    res
}

async fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut app::App,
    client: &WoltApiClient,
) -> Result<()> {
    loop {
        terminal
            .draw(|f| screens::draw(f, app))
            .map_err(|e| WoltError::Config(format!("TUI draw failed: {e}")))?;

        match events::poll_event(Duration::from_millis(120))
            .map_err(|e| WoltError::Config(format!("TUI event error: {e}")))?
        {
            events::UiEvent::Key(key) => {
                if app.handle_key(key, client).await {
                    break;
                }
            }
            events::UiEvent::Tick => {}
        }
    }
    Ok(())
}
