use crossterm::event::{KeyCode, KeyEvent};

use crate::app::{App, Focus, Screen, SetupMode};

impl App {
    pub(super) fn key_setup_provider(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.setup_mode = SetupMode::Idle;
                self.setup_input.clear();
            }
            KeyCode::Tab => {
                self.cycle_setup_provider();
                self.setup_input.clear();
            }
            KeyCode::Enter => self.dispatch_connect_provider_key(),
            KeyCode::Backspace => {
                self.setup_input.pop();
            }
            KeyCode::Char(ch) => self.setup_input.push(ch),
            _ => {}
        }
    }

    pub(super) fn key_setup_workspace(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.setup_mode = SetupMode::Idle;
                self.setup_input.clear();
            }
            KeyCode::Enter => self.dispatch_set_workspace(),
            KeyCode::Backspace => {
                self.setup_input.pop();
            }
            KeyCode::Char(ch) => self.setup_input.push(ch),
            _ => {}
        }
    }

    pub(super) fn key_setup_local(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.setup_mode = SetupMode::Idle;
                self.setup_local_models.clear();
            }
            KeyCode::Tab => {
                self.cycle_setup_local();
                self.setup_local_models.clear();
            }
            KeyCode::Enter => self.dispatch_probe_local(),
            KeyCode::Char(ch) if ch.is_ascii_digit() => {
                let index = ch.to_digit(10).unwrap_or(0) as usize;
                if index >= 1 && index <= self.setup_local_models.len() {
                    let model = self.setup_local_models[index - 1].id.clone();
                    self.dispatch_connect_local(model);
                }
            }
            _ => {}
        }
    }

    pub(super) fn key_setup_idle(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.screen = Screen::Start;
                self.focus = if self
                    .status
                    .as_ref()
                    .is_some_and(|status| status.needs_start())
                {
                    Focus::StartAction
                } else {
                    Focus::Composer
                };
            }
            KeyCode::Enter => {
                if self
                    .status
                    .as_ref()
                    .is_some_and(|status| status.needs_start())
                {
                    self.dispatch_start_daemon();
                } else if self.can_rename_bot() {
                    self.dispatch_rename();
                } else if self.can_create_bot() {
                    self.dispatch_create_main_bot();
                } else {
                    let text = self.setup_missing_text();
                    self.set_notice(text);
                }
            }
            KeyCode::Char('a') if !self.provider_connected() => {
                self.setup_mode = SetupMode::ProviderKey;
                self.setup_input.clear();
            }
            KeyCode::Char('b') if !self.provider_connected() => {
                self.begin_plan_key_setup();
                self.set_notice("OpenCode Go and Command Code use a plan key; tab switches");
            }
            KeyCode::Char('c') if !self.provider_connected() => self.dispatch_probe_local(),
            KeyCode::Char('w') if !self.workspace_set() => {
                self.setup_mode = SetupMode::Workspace;
                self.setup_input.clear();
            }
            KeyCode::Char('s')
                if self
                    .status
                    .as_ref()
                    .is_some_and(|status| status.needs_start()) =>
            {
                self.dispatch_start_daemon();
            }
            KeyCode::Char(ch) => self.insert_char(ch),
            KeyCode::Backspace if self.can_rename_bot() || self.can_create_bot() => {
                self.rename_input.pop();
            }
            _ => {}
        }
    }
}
