use crossterm::event::{KeyCode, KeyEvent};

use crate::app::{App, Focus, Screen, SetupMode};

impl App {
    pub(super) fn recall_history(&mut self, step: isize) {
        if self.history.is_empty() {
            return;
        }
        if step < 0 {
            let next = match self.history_index {
                Some(index) => index.saturating_sub(1),
                None => self.history.len() - 1,
            };
            self.history_index = Some(next);
            self.set_composer(self.history[next].clone());
        } else if let Some(index) = self.history_index {
            if index + 1 < self.history.len() {
                self.history_index = Some(index + 1);
                self.set_composer(self.history[index + 1].clone());
            } else {
                self.history_index = None;
                self.composer_clear();
            }
        }
    }

    pub(super) fn insert_char(&mut self, ch: char) {
        match self.screen {
            Screen::FirstRun => self.insert_setup_char(ch),
            Screen::PrivateChat => {
                if self.focus == Focus::Composer {
                    self.composer_insert_char(ch);
                }
            }
            Screen::Start | Screen::Chat => {
                if self.focus == Focus::StartAction {
                    self.focus = Focus::Composer;
                }
                if self.focus == Focus::Composer {
                    self.composer_insert_char(ch);
                    self.history_index = None;
                    self.work.t6.mention_dismissed = false;
                }
            }
            _ => {}
        }
    }

    fn insert_setup_char(&mut self, ch: char) {
        if self.can_rename_bot() || self.can_create_bot() {
            self.rename_input.push(ch);
        } else if matches!(
            self.setup_mode,
            SetupMode::ProviderKey | SetupMode::Workspace
        ) {
            self.setup_input.push(ch);
        } else {
            let text = self.setup_missing_text();
            self.set_notice(text);
        }
    }

    pub(super) fn clear_composer(&mut self) {
        if self.focus == Focus::Composer {
            self.composer_clear();
            self.history_index = None;
            self.composer_expanded = false;
            self.work.t6.mention_dismissed = false;
        }
    }

    pub(super) fn delete_prev_word(&mut self) {
        if self.focus != Focus::Composer || self.composer.is_empty() {
            return;
        }
        self.composer_delete_prev_word();
        self.history_index = None;
    }

    pub(super) fn insert_newline(&mut self) {
        if self.screen != Screen::FirstRun && self.focus == Focus::Composer {
            self.composer_insert_newline();
            self.history_index = None;
        }
    }

    pub(super) fn insert_paste(&mut self, text: &str) {
        if self.screen == Screen::FirstRun {
            self.insert_setup_paste(text);
            return;
        }
        if self.focus != Focus::Composer {
            return;
        }
        for ch in text.chars() {
            match ch {
                '\r' => {}
                '\n' | '\t' => self.insert_newline(),
                ch if !ch.is_control() => self.insert_char(ch),
                _ => {}
            }
        }
    }

    pub(super) fn handle_composer_edit_key(
        &mut self,
        key: &KeyEvent,
        ctrl: bool,
        alt: bool,
    ) -> bool {
        if self.focus != Focus::Composer {
            return false;
        }
        match key.code {
            KeyCode::Left => {
                if ctrl || alt {
                    self.composer_move_word_left();
                } else {
                    self.composer_move_left();
                }
            }
            KeyCode::Right => {
                if ctrl || alt {
                    self.composer_move_word_right();
                } else {
                    self.composer_move_right();
                }
            }
            KeyCode::Home => self.composer_move_home(),
            KeyCode::End => self.composer_move_end(),
            KeyCode::Delete => {
                if ctrl || alt {
                    self.composer_delete_next_word();
                } else {
                    self.composer_delete();
                }
            }
            KeyCode::Backspace if ctrl || alt => {
                self.composer_delete_prev_word();
            }
            KeyCode::Char('a' | 'A') if ctrl => self.composer_move_home(),
            _ => return false,
        }
        self.history_index = None;
        true
    }

    fn insert_setup_paste(&mut self, text: &str) {
        match self.setup_mode {
            SetupMode::ProviderKey | SetupMode::Workspace => {
                for ch in text.chars() {
                    if !ch.is_control() {
                        self.setup_input.push(ch);
                    }
                }
            }
            SetupMode::Idle => {
                if self.can_rename_bot() || self.can_create_bot() {
                    for ch in text.chars() {
                        if !ch.is_control() {
                            self.rename_input.push(ch);
                        }
                    }
                }
            }
            SetupMode::Local => {}
        }
    }
}
