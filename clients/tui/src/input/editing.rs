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
            self.composer = self.history[next].clone();
        } else if let Some(index) = self.history_index {
            if index + 1 < self.history.len() {
                self.history_index = Some(index + 1);
                self.composer = self.history[index + 1].clone();
            } else {
                self.history_index = None;
                self.composer.clear();
            }
        }
    }

    pub(super) fn insert_char(&mut self, ch: char) {
        match self.screen {
            Screen::FirstRun => self.insert_setup_char(ch),
            Screen::PrivateChat => {
                if self.focus == Focus::Composer {
                    self.composer.push(ch);
                }
            }
            Screen::Start | Screen::Chat => {
                if self.focus == Focus::StartAction {
                    self.focus = Focus::Composer;
                }
                if self.focus == Focus::Composer {
                    self.composer.push(ch);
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
            self.composer.clear();
            self.history_index = None;
            self.composer_expanded = false;
            self.work.t6.mention_dismissed = false;
        }
    }

    pub(super) fn delete_prev_word(&mut self) {
        if self.focus != Focus::Composer || self.composer.is_empty() {
            return;
        }
        while self.composer.ends_with(char::is_whitespace) {
            self.composer.pop();
        }
        while self
            .composer
            .chars()
            .last()
            .is_some_and(|ch| !ch.is_whitespace())
        {
            self.composer.pop();
        }
        self.history_index = None;
    }

    pub(super) fn insert_newline(&mut self) {
        if self.screen != Screen::FirstRun && self.focus == Focus::Composer {
            self.composer.push('\n');
            self.composer_expanded = true;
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
