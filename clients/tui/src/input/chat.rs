use crossterm::event::{KeyCode, KeyEvent};

use crate::app::{App, Focus};
use crate::transcript::ItemKind;

impl App {
    pub(super) fn key_chat(&mut self, key: KeyEvent, ctrl: bool, alt: bool, shift: bool) {
        if self.focus == Focus::Stream {
            self.key_stream(key);
            return;
        }
        if ctrl && matches!(key.code, KeyCode::Char('j' | 'J')) {
            self.insert_newline();
            return;
        }
        match key.code {
            KeyCode::Esc => self.handle_esc_chat(),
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
                self.composer.pop();
                self.history_index = None;
            }
            KeyCode::Up => {
                if self.composer.is_empty() {
                    self.recall_history(-1);
                }
            }
            KeyCode::Down if self.composer.is_empty() => self.recall_history(1),
            _ => {}
        }
    }

    fn handle_esc_chat(&mut self) {
        if self.active_run().is_some() {
            self.dispatch_cancel();
            return;
        }
        if self.focus == Focus::Stream {
            self.focus = Focus::Composer;
            self.stream_focus = None;
            return;
        }
        if !self.composer.is_empty() {
            self.composer.clear();
            self.history_index = None;
            return;
        }
        let items = self.timeline();
        if !items.is_empty() {
            self.focus = Focus::Stream;
            self.stream_focus = Some(items.len() - 1);
        }
    }

    fn key_stream(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Esc {
            self.focus = Focus::Composer;
            self.stream_focus = None;
            return;
        }
        let items = self.timeline();
        let len = items.len();
        if len == 0 {
            return;
        }
        let current = self.stream_focus.unwrap_or(len - 1).min(len - 1);
        let kind = items[current].kind.clone();
        if key.code == KeyCode::Char('v')
            && !matches!(kind, ItemKind::Approval(_) | ItemKind::Batch(_))
            && self.current_chat_handoff().is_some()
        {
            self.open_handoff_items();
            return;
        }
        match kind {
            ItemKind::Approval(id) => self.key_approval(key, &id, &items, current),
            ItemKind::Batch(ids) => self.key_batch(key, &ids, current, len),
            _ => self.key_block(key, &items, current),
        }
    }

    fn key_approval(
        &mut self,
        key: KeyEvent,
        id: &str,
        items: &[crate::transcript::Item],
        current: usize,
    ) {
        if self.move_approval_focus(key, items, current, false) {
            return;
        }
        match key.code {
            KeyCode::Char('a') => self.dispatch_decide_approval(id, "approve_once"),
            KeyCode::Char('c') => self.dispatch_decide_approval(id, "approve_class"),
            KeyCode::Char('d') => self.dispatch_decide_approval(id, "deny"),
            KeyCode::Char('v') => self.open_approval_record(id),
            KeyCode::Char('r') => {
                if let Some(approval) = self.work.approvals.iter().find(|item| item.id == id) {
                    let run_id = approval.run_id.clone();
                    self.open_run_detail(&run_id);
                }
            }
            KeyCode::Enter => {}
            _ => {}
        }
    }

    pub(super) fn move_approval_focus(
        &mut self,
        key: KeyEvent,
        items: &[crate::transcript::Item],
        current: usize,
        private: bool,
    ) -> bool {
        let target = match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                super::stream_nav::step(self, items, current, 1, private)
            }
            KeyCode::Char('k') | KeyCode::Up => {
                super::stream_nav::step(self, items, current, -1, private)
            }
            KeyCode::Char('g') | KeyCode::End => {
                super::stream_nav::edge(self, items, true, private)
            }
            KeyCode::Char('G') | KeyCode::Home => {
                super::stream_nav::edge(self, items, false, private)
            }
            KeyCode::PageUp => super::stream_nav::step(self, items, current, -5, private),
            KeyCode::PageDown => super::stream_nav::step(self, items, current, 5, private),
            _ => return false,
        };
        if private {
            self.private.stream_focus = Some(target);
        } else {
            self.stream_focus = Some(target);
        }
        true
    }

    fn key_batch(&mut self, key: KeyEvent, ids: &[String], current: usize, len: usize) {
        if ids.is_empty() {
            return;
        }
        let selected = self.work.batch_selected.min(ids.len() - 1);
        match key.code {
            KeyCode::Tab => {
                self.work.batch_selected = (selected + 1) % ids.len();
            }
            KeyCode::Char('A') => self.dispatch_batch_approve(),
            KeyCode::Char('a') => self.dispatch_decide_approval(&ids[selected], "approve_once"),
            KeyCode::Char('c') => self.dispatch_decide_approval(&ids[selected], "approve_class"),
            KeyCode::Char('d') => self.dispatch_decide_approval(&ids[selected], "deny"),
            KeyCode::Char('v') => self.open_approval_record(&ids[selected]),
            KeyCode::Char('r') => {
                if let Some(run_id) = self.current_run_id() {
                    self.open_run_detail(&run_id);
                }
            }
            KeyCode::Enter => {}
            KeyCode::Char('j') | KeyCode::Down => {
                self.stream_focus = Some((current + 1).min(len - 1));
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.stream_focus = Some(current.saturating_sub(1));
            }
            _ => {}
        }
    }

    fn key_block(&mut self, key: KeyEvent, items: &[crate::transcript::Item], current: usize) {
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.stream_focus = Some(super::stream_nav::step(self, items, current, 1, false));
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.stream_focus = Some(super::stream_nav::step(self, items, current, -1, false));
            }
            KeyCode::Char('g') | KeyCode::End => {
                self.stream_focus = Some(super::stream_nav::edge(self, items, true, false));
            }
            KeyCode::Char('G') | KeyCode::Home => {
                self.stream_focus = Some(super::stream_nav::edge(self, items, false, false));
            }
            KeyCode::Char('x') | KeyCode::Enter | KeyCode::Char('o') => {
                super::stream_nav::toggle(self, items, current, false);
            }
            KeyCode::Char('s') => self.dispatch_cancel(),
            KeyCode::Char('r') => {
                if let Some(run_id) = self.current_run_id() {
                    self.open_run_detail(&run_id);
                } else {
                    self.set_notice("no run to open receipts for");
                }
            }
            KeyCode::Char('d') => {
                if let Some(run_id) = self.current_run_id() {
                    self.open_coding(&run_id);
                } else {
                    self.set_notice("no run to open the diff for");
                }
            }
            KeyCode::PageUp => {
                self.stream_focus = Some(super::stream_nav::step(self, items, current, -5, false));
            }
            KeyCode::PageDown => {
                self.stream_focus = Some(super::stream_nav::step(self, items, current, 5, false));
            }
            _ => {}
        }
    }
}
