use crossterm::event::{KeyCode, KeyEvent};

use crate::app::{App, Focus};
use crate::transcript::ItemKind;
use crate::ui::edge_cases::has_recovery_banner;
use crate::ui::status_line::{daemon_offline, daily_cap_reached};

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
        let items = self.timeline();
        if !items.is_empty() {
            self.focus = Focus::Stream;
            self.stream_focus = Some(items.len() - 1);
            self.work.t6.stream_inner_scroll = 0;
            self.work.t6.stream_new_below = 0;
        }
    }

    fn key_stream(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Esc {
            self.focus = Focus::Composer;
            self.stream_focus = None;
            self.work.t6.stream_inner_scroll = 0;
            self.work.t6.stream_new_below = 0;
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
            && !matches!(
                kind,
                ItemKind::Approval(_) | ItemKind::Batch(_) | ItemKind::Question(_)
            )
            && self.current_chat_handoff().is_some()
        {
            self.open_handoff_items();
            return;
        }
        match kind {
            ItemKind::Approval(id) => self.key_approval(key, &id, &items, current),
            ItemKind::Batch(ids) => self.key_batch(key, &ids, current, len),
            ItemKind::Question(q) => self.key_question(key, &q, &items, current),
            ItemKind::QuestionAnswered(ans) => {
                if key.code == KeyCode::Char('e') {
                    self.focus = Focus::Composer;
                    self.stream_focus = None;
                    self.set_composer(ans.answer);
                } else {
                    self.key_block(key, &items, current);
                }
            }
            _ => self.key_block(key, &items, current),
        }
    }

    fn key_question(
        &mut self,
        key: KeyEvent,
        q: &crate::work::question::QuestionCard,
        items: &[crate::transcript::Item],
        current: usize,
    ) {
        if self.work.t6.question_typing_custom {
            self.key_question_custom(key);
            return;
        }
        let opt_count = q.options.len() + 1;
        let custom_idx = q.options.len();
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.work.t6.question_selected =
                    (self.work.t6.question_selected + 1).min(opt_count - 1);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.work.t6.question_selected = self.work.t6.question_selected.saturating_sub(1);
            }
            KeyCode::Char(d @ '1'..='9') => {
                let idx = (d as usize) - ('1' as usize);
                if idx < opt_count {
                    self.work.t6.question_selected = idx;
                    self.work.t6.question_typing_custom = idx == custom_idx;
                }
            }
            KeyCode::Enter => {
                let idx = self.work.t6.question_selected.min(opt_count - 1);
                if idx == custom_idx {
                    self.work.t6.question_typing_custom = true;
                } else if let Some(opt) = q.options.get(idx) {
                    self.dispatch_send(opt.label.clone());
                }
            }
            KeyCode::Tab => {
                self.work.t6.question_index += 1;
                self.stream_focus = Some(super::stream_nav::step(self, items, current, 1, false));
            }
            _ => self.key_block(key, items, current),
        }
    }

    fn key_question_custom(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.work.t6.question_typing_custom = false,
            KeyCode::Enter => {
                let answer = self.work.t6.question_custom.trim().to_string();
                if !answer.is_empty() {
                    self.work.t6.question_typing_custom = false;
                    self.work.t6.question_custom.clear();
                    self.dispatch_send(answer);
                }
            }
            KeyCode::Backspace => {
                self.work.t6.question_custom.pop();
            }
            KeyCode::Char(ch) if !ch.is_control() => self.work.t6.question_custom.push(ch),
            _ => {}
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
                self.stream_focus = Some(super::stream_nav::step_or_scroll(
                    self, items, current, 1, false,
                ));
                super::stream_nav::update_new_below(self, items);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.stream_focus = Some(super::stream_nav::step_or_scroll(
                    self, items, current, -1, false,
                ));
                super::stream_nav::update_new_below(self, items);
            }
            KeyCode::Char('g') | KeyCode::End => {
                self.stream_focus = Some(super::stream_nav::edge(self, items, true, false));
                self.work.t6.stream_inner_scroll = 0;
                self.work.t6.stream_new_below = 0;
            }
            KeyCode::Char('G') | KeyCode::Home => {
                self.stream_focus = Some(super::stream_nav::edge(self, items, false, false));
                self.work.t6.stream_inner_scroll = 0;
                super::stream_nav::update_new_below(self, items);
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
            KeyCode::PageUp | KeyCode::PageDown => {
                let delta = if key.code == KeyCode::PageUp { -5 } else { 5 };
                let target = super::stream_nav::step(self, items, current, delta, false);
                self.stream_focus = Some(target);
                if target != current {
                    self.work.t6.stream_inner_scroll = 0;
                }
                super::stream_nav::update_new_below(self, items);
            }
            _ => {}
        }
    }
}
