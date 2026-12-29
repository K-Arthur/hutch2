use crossterm::event::{KeyCode, KeyEvent};

use crate::app::{App, Focus};
use crate::input::stream_nav;
use crate::transcript::{ItemKind, SendState};

impl App {
    pub(super) fn key_stream(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Esc {
            self.focus = Focus::Composer;
            self.stream_focus = None;
            self.work.t6.stream_inner_scroll = 0;
            self.work.t6.stream_new_below = 0;
            return;
        }
        let (len, current, class) = self.focused_stream_class();
        if len == 0 {
            return;
        }
        if key.code == KeyCode::Char('v')
            && !matches!(
                class,
                StreamClass::Approval(_)
                    | StreamClass::Batch(_)
                    | StreamClass::Question(_)
                    | StreamClass::Outgoing(_)
            )
            && self.current_chat_handoff().is_some()
        {
            self.open_handoff_items();
            return;
        }
        match class {
            StreamClass::Approval(id) => {
                let items = self.timeline();
                self.key_approval(key, &id, &items, current);
            }
            StreamClass::Batch(ids) => self.key_batch(key, &ids, current, len),
            StreamClass::Question(q) => {
                let items = self.timeline();
                self.key_question(key, &q, &items, current);
            }
            StreamClass::Answered(answer) => {
                if key.code == KeyCode::Char('e') {
                    self.focus = Focus::Composer;
                    self.stream_focus = None;
                    self.set_composer(answer);
                } else {
                    self.key_block(key, current, len);
                }
            }
            StreamClass::Outgoing(state) => self.key_outgoing(key, &state, current, len),
            StreamClass::Other => self.key_block(key, current, len),
        }
    }

    /// A message of yours with no run: Enter sends a refused one again, e takes it
    /// back to the composer, Delete drops it. Esc is not used here: it already
    /// stops a running run, and leaves the stream.
    fn key_outgoing(&mut self, key: KeyEvent, state: &SendState, current: usize, len: usize) {
        let queued = matches!(state, SendState::Queued);
        match key.code {
            KeyCode::Char('e') => self.edit_outgoing(queued),
            KeyCode::Delete => self.discard_outgoing(queued),
            KeyCode::Enter if !queued => self.retry_failed_send(),
            _ => self.key_block(key, current, len),
        }
    }

    /// How many items there are, which one has the focus, and what kind it is.
    fn focused_stream_class(&self) -> (usize, usize, StreamClass) {
        self.with_timeline(|items| {
            if items.is_empty() {
                return (0, 0, StreamClass::Other);
            }
            let current = self
                .stream_focus
                .unwrap_or(items.len() - 1)
                .min(items.len() - 1);
            let class = match &items[current].kind {
                ItemKind::Approval(id) => StreamClass::Approval(id.clone()),
                ItemKind::Batch(ids) => StreamClass::Batch(ids.clone()),
                ItemKind::Question(q) => StreamClass::Question(q.clone()),
                ItemKind::QuestionAnswered(ans) => StreamClass::Answered(ans.answer.clone()),
                ItemKind::Outgoing(out) => StreamClass::Outgoing(out.state.clone()),
                _ => StreamClass::Other,
            };
            (items.len(), current, class)
        })
    }

    fn key_block(&mut self, key: KeyEvent, current: usize, len: usize) {
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => self.stream_step(key, current, 1),
            KeyCode::Char('k') | KeyCode::Up => self.stream_step(key, current, -1),
            KeyCode::Char('g') | KeyCode::End => {
                let target = self.stream_edge(true, len);
                self.stream_focus = Some(target);
                self.work.t6.stream_inner_scroll = 0;
                self.work.t6.stream_new_below = 0;
            }
            KeyCode::Char('G') | KeyCode::Home => {
                let target = self.stream_edge(false, len);
                self.stream_focus = Some(target);
                self.work.t6.stream_inner_scroll = 0;
                let below = self.with_timeline(|items| {
                    stream_nav::new_below_for_focus(self, items, Some(target))
                });
                self.work.t6.stream_new_below = below;
            }
            KeyCode::Char('x') | KeyCode::Enter | KeyCode::Char('o') => {
                self.stream_toggle(current);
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
                self.stream_page(current, delta);
            }
            _ => {}
        }
    }

    fn stream_step(&mut self, _key: KeyEvent, current: usize, delta: isize) {
        let (next, inner) = self.with_timeline(|items| {
            stream_nav::plan_step_or_scroll(self, items, current, delta, false)
        });
        self.stream_focus = Some(next);
        if let Some(inner) = inner {
            self.work.t6.stream_inner_scroll = inner;
        }
        let below =
            self.with_timeline(|items| stream_nav::new_below_for_focus(self, items, Some(next)));
        self.work.t6.stream_new_below = below;
    }

    fn stream_page(&mut self, current: usize, delta: isize) {
        let target =
            self.with_timeline(|items| stream_nav::step(self, items, current, delta, false));
        self.stream_focus = Some(target);
        if target != current {
            self.work.t6.stream_inner_scroll = 0;
        }
        let below =
            self.with_timeline(|items| stream_nav::new_below_for_focus(self, items, Some(target)));
        self.work.t6.stream_new_below = below;
    }

    fn stream_edge(&self, newest: bool, len: usize) -> usize {
        if !self.compact_density() {
            return if newest { len.saturating_sub(1) } else { 0 };
        }
        self.with_timeline(|items| stream_nav::edge(self, items, newest, false))
    }

    fn stream_toggle(&mut self, current: usize) {
        let compact = self.compact_density();
        if compact {
            let terminal = self
                .current_run
                .as_ref()
                .map(|run| run.state.as_str())
                .unwrap_or(if self.sending {
                    "starting"
                } else {
                    "completed"
                });
            let terminal = crate::transcript::is_terminal_state(terminal);
            let key = self.with_timeline(|items| {
                crate::ui::transcript::group_for_index(items, current, true, terminal)
                    .map(|(key, _)| key)
                    .unwrap_or(current)
            });
            toggle_set(&mut self.compact_expanded, key);
        } else {
            toggle_set(&mut self.collapsed, current);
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
                self.stream_focus = Some(stream_nav::step(self, items, current, 1, false));
            }
            _ => self.key_block(key, current, items.len()),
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
        let computer = self
            .work
            .approvals
            .iter()
            .find(|approval| approval.id == id)
            .is_some_and(|approval| approval.is_computer());
        match key.code {
            KeyCode::Char('a') => self.dispatch_decide_approval(id, "approve_once"),
            KeyCode::Char('s') if computer => self.dispatch_decide_approval(id, "allow_run"),
            KeyCode::Char('c') if !computer => self.dispatch_decide_approval(id, "approve_class"),
            KeyCode::Char('d') => self.dispatch_decide_approval(id, "deny"),
            KeyCode::Char('v') if computer => self.dispatch_open_approval_picture(id),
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

    pub(crate) fn move_approval_focus(
        &mut self,
        key: KeyEvent,
        items: &[crate::transcript::Item],
        current: usize,
        private: bool,
    ) -> bool {
        let target = match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                stream_nav::step(self, items, current, 1, private)
            }
            KeyCode::Char('k') | KeyCode::Up => stream_nav::step(self, items, current, -1, private),
            KeyCode::Char('g') | KeyCode::End => stream_nav::edge(self, items, true, private),
            KeyCode::Char('G') | KeyCode::Home => stream_nav::edge(self, items, false, private),
            KeyCode::PageUp => stream_nav::step(self, items, current, -5, private),
            KeyCode::PageDown => stream_nav::step(self, items, current, 5, private),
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
            KeyCode::Char('s') => self.dispatch_decide_approval(&ids[selected], "allow_run"),
            KeyCode::Char('c') => self.dispatch_decide_approval(&ids[selected], "approve_class"),
            KeyCode::Char('d') => self.dispatch_decide_approval(&ids[selected], "deny"),
            KeyCode::Char('v') => {
                let computer = self
                    .work
                    .approvals
                    .iter()
                    .find(|approval| approval.id == ids[selected])
                    .is_some_and(|approval| approval.is_computer());
                if computer {
                    self.dispatch_open_approval_picture(&ids[selected]);
                } else {
                    self.open_approval_record(&ids[selected]);
                }
            }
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
}

enum StreamClass {
    Approval(String),
    Batch(Vec<String>),
    Question(crate::work::question::QuestionCard),
    Answered(String),
    Outgoing(SendState),
    Other,
}

fn toggle_set(set: &mut std::collections::HashSet<usize>, key: usize) {
    if !set.insert(key) {
        set.remove(&key);
    }
}
