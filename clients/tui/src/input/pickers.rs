use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::App;
use crate::app::pickers::POSTURES;
use crate::work::Overlay;

impl App {
    pub(super) fn model_picker_overlay_key(
        &mut self,
        key: KeyEvent,
        mut filter: String,
        mut selected: usize,
        for_next_run: bool,
    ) {
        let choices = self.picker_model_choices(&filter);
        let len = choices.len();
        match key.code {
            KeyCode::Esc => {
                self.overlay = Overlay::None;
                return;
            }
            KeyCode::Enter => {
                if let Some(choice) = choices.get(selected.min(len.saturating_sub(1))).cloned() {
                    self.overlay = Overlay::None;
                    self.apply_picker_model(choice, for_next_run);
                } else {
                    self.overlay = Overlay::None;
                    self.set_notice("no matching model");
                }
                return;
            }
            KeyCode::Down if len > 0 => selected = (selected + 1).min(len - 1),
            KeyCode::Up => selected = selected.saturating_sub(1),
            KeyCode::Char('j') if filter.is_empty() => {
                if len > 0 {
                    selected = (selected + 1).min(len - 1);
                }
            }
            KeyCode::Char('k') if filter.is_empty() => selected = selected.saturating_sub(1),
            KeyCode::Char('s') if filter.is_empty() => {
                self.open_models();
                return;
            }
            KeyCode::Backspace => {
                filter.pop();
                selected = 0;
            }
            KeyCode::Char(ch)
                if !key.modifiers.contains(KeyModifiers::CONTROL)
                    && !key.modifiers.contains(KeyModifiers::ALT)
                    && !ch.is_control() =>
            {
                filter.push(ch);
                selected = 0;
            }
            _ => {}
        }
        let max = self.picker_model_choices(&filter).len().saturating_sub(1);
        self.overlay = Overlay::ModelPicker {
            filter,
            selected: selected.min(max),
            for_next_run,
        };
    }

    pub(super) fn private_model_picker_overlay_key(
        &mut self,
        key: KeyEvent,
        mut filter: String,
        mut selected: usize,
    ) {
        let choices = self.private_model_choices(&filter);
        let len = choices.len();
        match key.code {
            KeyCode::Esc => {
                self.overlay = Overlay::None;
                return;
            }
            KeyCode::Enter => {
                if let Some(choice) = choices.get(selected.min(len.saturating_sub(1))).cloned() {
                    self.overlay = Overlay::None;
                    self.select_private_model(choice);
                } else {
                    self.overlay = Overlay::None;
                    self.set_notice("no matching model");
                }
                return;
            }
            KeyCode::Down if len > 0 => selected = (selected + 1).min(len - 1),
            KeyCode::Up => selected = selected.saturating_sub(1),
            KeyCode::Char('j') if filter.is_empty() => {
                if len > 0 {
                    selected = (selected + 1).min(len - 1);
                }
            }
            KeyCode::Char('k') if filter.is_empty() => selected = selected.saturating_sub(1),
            KeyCode::Backspace => {
                filter.pop();
                selected = 0;
            }
            KeyCode::Char(ch)
                if !key.modifiers.contains(KeyModifiers::CONTROL)
                    && !key.modifiers.contains(KeyModifiers::ALT)
                    && !ch.is_control() =>
            {
                filter.push(ch);
                selected = 0;
            }
            _ => {}
        }
        let max = self.private_model_choices(&filter).len().saturating_sub(1);
        self.overlay = Overlay::PrivateModelPicker {
            filter,
            selected: selected.min(max),
        };
    }

    pub(super) fn posture_switcher_overlay_key(&mut self, key: KeyEvent, mut selected: usize) {
        let last = POSTURES.len().saturating_sub(1);
        match key.code {
            KeyCode::Esc => {
                self.overlay = Overlay::None;
                return;
            }
            KeyCode::Down | KeyCode::Char('j') => selected = (selected + 1).min(last),
            KeyCode::Up | KeyCode::Char('k') => selected = selected.saturating_sub(1),
            KeyCode::Enter => {
                self.apply_posture_choice(selected.min(last));
                return;
            }
            _ => {}
        }
        self.overlay = Overlay::PostureSwitcher { selected };
    }
}
