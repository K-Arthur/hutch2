use crossterm::event::{KeyCode, KeyEvent};

use crate::app::{App, Focus};
use crate::ui::edge_cases::has_recovery_banner;
use crate::ui::status_line::{daemon_offline, daily_cap_reached};
mod stream;

impl App {
    pub(super) fn key_chat(&mut self, key: KeyEvent, ctrl: bool, alt: bool, shift: bool) {
        if self.focus == Focus::Stream {
            self.key_stream(key);
            return;
        }
        if self.handle_mention_key(key) {
            return;
        }
        if ctrl && matches!(key.code, KeyCode::Char('j' | 'J')) {
            self.insert_newline();
            return;
        }
        if self.handle_composer_edit_key(&key, ctrl, alt) {
            return;
        }
        if self.composer.is_empty() && !ctrl && !alt && self.handle_chat_recovery_key(key.code) {
            return;
        }
        match key.code {
            KeyCode::Esc => self.handle_esc_chat(),
            KeyCode::PageUp => self.scroll_transcript_from_composer(-5, false),
            KeyCode::PageDown => self.scroll_transcript_from_composer(5, false),
            KeyCode::Tab => {
                let _ = self.try_tab_complete();
            }
            KeyCode::Enter => {
                if shift {
                    self.insert_newline();
                } else if !self.composer.is_empty() {
                    let prompt = self.composer.clone();
                    self.dispatch_send(prompt);
                }
            }
            KeyCode::Char(ch) if !ctrl && !alt => self.insert_char(ch),
            KeyCode::Backspace => {
                if self.composer_backspace() {
                    self.history_index = None;
                    self.work.t6.mention_dismissed = false;
                }
            }
            KeyCode::Up if self.composer.is_empty() || self.history_index.is_some() => {
                self.recall_history(-1);
            }
            KeyCode::Down if self.composer.is_empty() || self.history_index.is_some() => {
                self.recall_history(1);
            }
            _ => {}
        }
    }

    pub(super) fn handle_chat_recovery_key(&mut self, code: KeyCode) -> bool {
        if !has_recovery_banner(self) {
            return false;
        }
        match code {
            KeyCode::Char('s') if daemon_offline(self) => self.dispatch_start_daemon(),
            KeyCode::Char('r') if daemon_offline(self) => {
                self.dispatch_refresh_all();
                self.set_notice("retrying daemon connection");
            }
            KeyCode::Char('e') if daily_cap_reached(self) => {
                self.open_spend_overlay();
                self.open_caps_edit(0);
            }
            KeyCode::Char('o') if daemon_offline(self) || daily_cap_reached(self) => {
                self.open_local_ollama_switch()
            }
            _ => return false,
        }
        true
    }

    fn handle_esc_chat(&mut self) {
        if self.dismiss_voice_error() {
            return;
        }
        if self.active_run().is_some() {
            self.dispatch_cancel();
            return;
        }
        if self.focus == Focus::Stream {
            self.focus = Focus::Composer;
            self.stream_focus = None;
            self.work.t6.stream_inner_scroll = 0;
            self.work.t6.stream_new_below = 0;
            return;
        }
        if !self.composer.is_empty() {
            self.composer_clear();
            self.history_index = None;
            return;
        }
        let len = self.with_timeline(|items| items.len());
        if len > 0 {
            self.focus = Focus::Stream;
            self.stream_focus = Some(len - 1);
            self.work.t6.stream_inner_scroll = 0;
            self.work.t6.stream_new_below = 0;
        }
    }
}
