use crossterm::event::{self, Event, KeyEvent, KeyEventKind};
use std::time::Duration;

pub enum UiEvent {
    Key(KeyEvent),
    Tick,
}

pub fn poll_event(timeout: Duration) -> std::io::Result<UiEvent> {
    if event::poll(timeout)? {
        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Press {
                return Ok(UiEvent::Key(key));
            }
        }
    }
    Ok(UiEvent::Tick)
}
