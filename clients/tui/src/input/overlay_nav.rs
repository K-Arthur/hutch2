use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::{App, Overlay};
use crate::input::PaletteAction;
use crate::keys::{self, ACTIONS, GO_TO_ENTRIES};

impl App {
    pub(super) fn help_overlay_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Esc
            || (key.modifiers.contains(KeyModifiers::CONTROL)
                && matches!(key.code, KeyCode::Char('/')))
        {
            self.overlay = Overlay::None;
            return;
        }
        if key.code == KeyCode::Char('q') && key.modifiers.is_empty() {
            self.quit_requested = true;
            return;
        }
        if let Some(offset) = scroll_delta(&key) {
            let total = keys::help_line_count(
                self.screen,
                self.focus,
                self.current_chat_handoff().is_some(),
            );
            self.work.help_scroll = self
                .work
                .help_scroll
                .saturating_add_signed(offset)
                .min(total.saturating_sub(1));
        }
    }

    pub(super) fn palette_overlay_key(
        &mut self,
        key: KeyEvent,
        mut filter: String,
        mut selected: usize,
    ) {
        let entries = self.palette_entries(&filter);
        let len = entries.len();
        match key.code {
            KeyCode::Esc => {
                self.overlay = Overlay::None;
                return;
            }
            KeyCode::Enter => {
                if let Some((_, action)) = entries.get(selected.min(len.saturating_sub(1))).cloned()
                {
                    self.overlay = Overlay::None;
                    self.run_palette_action(action);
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
            KeyCode::Char('k') if filter.is_empty() => {
                selected = selected.saturating_sub(1);
            }
            KeyCode::Backspace => {
                filter.pop();
                selected = 0;
            }
            KeyCode::Char('q') if filter.is_empty() && key.modifiers.is_empty() => {
                self.quit_requested = true;
                return;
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
        if !matches!(self.overlay, Overlay::None) {
            self.overlay = Overlay::Palette { filter, selected };
        }
    }

    pub(super) fn switcher_overlay_key(
        &mut self,
        key: KeyEvent,
        mut filter: String,
        mut selected: usize,
    ) {
        let entries = self.switcher_entries(&filter);
        let len = entries.len();
        match key.code {
            KeyCode::Esc => {
                self.overlay = Overlay::None;
                return;
            }
            KeyCode::Enter => {
                self.choose_switcher(selected.min(len.saturating_sub(1)));
                return;
            }
            KeyCode::Down => {
                if len > 0 {
                    selected = (selected + 1).min(len - 1);
                }
            }
            KeyCode::Up => selected = selected.saturating_sub(1),
            KeyCode::PageDown if len > 0 => selected = (selected + 5).min(len - 1),
            KeyCode::PageUp => selected = selected.saturating_sub(5),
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
        if !matches!(self.overlay, Overlay::None) {
            let entries = self.switcher_entries(&filter);
            let max = entries.len().saturating_sub(1);
            self.overlay = Overlay::Switcher {
                filter,
                selected: selected.min(max),
            };
        }
    }

    pub(super) fn new_chat_overlay_key(&mut self, key: KeyEvent, mut selected: usize) {
        let bots = self.new_chat_bots();
        let len = bots.len();
        match key.code {
            KeyCode::Esc => self.overlay = Overlay::None,
            KeyCode::Enter => {
                self.choose_new_chat(selected.min(len.saturating_sub(1)));
                if matches!(self.overlay, Overlay::NewChat { .. }) && len > 0 {
                    self.overlay = Overlay::NewChat {
                        selected: selected.min(len - 1),
                    };
                }
            }
            KeyCode::Down | KeyCode::Char('j') if len > 0 => {
                selected = (selected + 1).min(len - 1);
                self.overlay = Overlay::NewChat { selected };
            }
            KeyCode::Up | KeyCode::Char('k') => {
                selected = selected.saturating_sub(1);
                self.overlay = Overlay::NewChat { selected };
            }
            _ => {}
        }
    }

    pub(super) fn actions_overlay_key(&mut self, key: KeyEvent, mut selected: usize) {
        let len = ACTIONS.len();
        match key.code {
            KeyCode::Esc => self.overlay = Overlay::None,
            KeyCode::Down | KeyCode::Char('j') => {
                selected = (selected + 1).min(len - 1);
                self.overlay = Overlay::Actions { selected };
            }
            KeyCode::Up | KeyCode::Char('k') => {
                selected = selected.saturating_sub(1);
                self.overlay = Overlay::Actions { selected };
            }
            KeyCode::Enter => {
                self.overlay = Overlay::None;
                match selected.min(len - 1) {
                    0 | 1 => self.overlay = Overlay::NewChat { selected: 0 },
                    2 => self.open_models(),
                    3 => self.open_search(),
                    4 => {
                        self.overlay = Overlay::Help;
                        self.work.help_scroll = 0;
                    }
                    5 => self.open_posture_switcher(),
                    6 => self.cycle_theme(),
                    7 => self.toggle_density(),
                    8 => self.open_private_chat(),
                    9 => self.clear_composer(),
                    10 => {
                        let id = self.active_bot_id.clone();
                        self.open_bot_settings(&id);
                    }
                    _ => {}
                }
            }
            KeyCode::Char(ch) if !ch.is_control() => {
                self.overlay = Overlay::None;
                self.set_composer(format!("/{ch}"));
                self.work.t6.mention_dismissed = false;
                self.work.t6.mention_selected = 0;
            }
            _ => {}
        }
    }

    pub(super) fn go_to_overlay_key(&mut self, key: KeyEvent, mut selected: usize) {
        let len = GO_TO_ENTRIES.len();
        match key.code {
            KeyCode::Esc => {
                self.overlay = Overlay::None;
                return;
            }
            KeyCode::Down | KeyCode::Char('j') => selected = (selected + 1).min(len - 1),
            KeyCode::Up | KeyCode::Char('k') => selected = selected.saturating_sub(1),
            KeyCode::Enter => {
                self.choose_go_to(selected.min(len - 1));
                return;
            }
            KeyCode::Char(ch @ '0'..='9') => {
                let index = if ch == '0' {
                    9
                } else {
                    ch.to_digit(10).unwrap_or(1) as usize - 1
                };
                self.choose_go_to(index);
                return;
            }
            KeyCode::Char(ch) => {
                let index = match ch.to_ascii_lowercase() {
                    'c' => Some(0),
                    'a' => Some(1),
                    'u' => Some(2),
                    'b' => Some(3),
                    'h' => Some(4),
                    '/' => Some(5),
                    'f' => Some(6),
                    'r' => Some(7),
                    'l' => Some(8),
                    's' => Some(9),
                    'p' => Some(10),
                    't' => Some(11),
                    'o' => Some(12),
                    'k' => Some(13),
                    'm' => Some(14),
                    _ => None,
                };
                if index == Some(14) {
                    self.open_models();
                    return;
                }
                if let Some(index) = index {
                    self.choose_go_to(index);
                    return;
                }
            }
            _ => {}
        }
        self.overlay = Overlay::GoTo { selected };
    }

    fn choose_go_to(&mut self, index: usize) {
        match index {
            0 => self.run_palette_action(PaletteAction::MainChat),
            1 => self.open_activity(),
            2 => self.open_assistants(None),
            3 => self.open_all_bots(),
            4 => self.open_history(),
            5 => self.open_search(),
            6 => self.open_feed(),
            7 => self.open_routines(),
            8 => self.open_files(),
            9 => self.open_settings(),
            10 => self.open_providers(),
            11 => self.open_themes(),
            12 => self.open_conversations(),
            13 => self.open_packages(),
            14 => self.open_models(),
            _ => self.overlay = Overlay::None,
        }
    }

    pub(super) fn handoff_overlay_key(&mut self, key: KeyEvent, chat_id: String, scroll: usize) {
        if key.code == KeyCode::Esc {
            self.overlay = Overlay::None;
            return;
        }
        if let Some(offset) = scroll_delta(&key) {
            let next = scroll.saturating_add_signed(offset);
            self.overlay = Overlay::HandoffItems {
                chat_id,
                scroll: next,
            };
        }
    }

    pub(super) fn memory_overlay_key(&mut self, key: KeyEvent, index: usize, scroll: usize) {
        if key.code == KeyCode::Esc {
            self.overlay = Overlay::None;
            return;
        }
        if let Some(offset) = scroll_delta(&key) {
            let next = scroll.saturating_add_signed(offset);
            self.overlay = Overlay::Memory {
                index,
                scroll: next,
            };
        }
    }
}

fn scroll_delta(key: &KeyEvent) -> Option<isize> {
    match key.code {
        KeyCode::Char('k') | KeyCode::Up => Some(-1),
        KeyCode::Char('j') | KeyCode::Down => Some(1),
        KeyCode::PageUp => Some(-6),
        KeyCode::PageDown => Some(6),
        KeyCode::Char('G') | KeyCode::Home => Some(isize::MIN / 4),
        KeyCode::Char('g') | KeyCode::End => Some(isize::MAX / 4),
        _ => None,
    }
}
