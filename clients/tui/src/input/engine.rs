use crossterm::event::{KeyCode, KeyEvent};

use crate::app::engine::ENGINE_ACTIONS;
use crate::app::{App, Overlay};

impl App {
    pub(super) fn engine_overlay_key(&mut self, key: KeyEvent, selected: usize) {
        let last = ENGINE_ACTIONS.len().saturating_sub(1);
        let mut selected = selected.min(last);
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                self.overlay = Overlay::None;
                return;
            }
            KeyCode::Down | KeyCode::Char('j') => selected = (selected + 1).min(last),
            KeyCode::Up | KeyCode::Char('k') => selected = selected.saturating_sub(1),
            KeyCode::Char('r') => {
                self.activate_engine_action(3);
                return;
            }
            KeyCode::Enter => {
                self.activate_engine_action(selected);
                return;
            }
            _ => {}
        }
        self.overlay = Overlay::Engine { selected };
    }
}
