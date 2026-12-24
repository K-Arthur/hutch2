use crossterm::event::{KeyCode, KeyEvent};

use crate::app::{App, Focus};
use crate::transcript::ItemKind;

impl App {
    pub(super) fn key_private(&mut self, key: KeyEvent, ctrl: bool, alt: bool, shift: bool) {
        if self.focus == Focus::Stream {
            self.key_private_stream(key);
            return;
        }
        if ctrl && matches!(key.code, KeyCode::Char('j' | 'J')) {
            self.insert_newline();
            return;
        }
        if self.handle_composer_edit_key(&key, ctrl, alt) {
            return;
        }
        match key.code {
            KeyCode::Esc => self.close_private_chat(),
            KeyCode::PageUp => self.scroll_transcript_from_composer(-5, true),
            KeyCode::PageDown => self.scroll_transcript_from_composer(5, true),
            KeyCode::Enter => {
                if shift {
                    self.insert_newline();
                } else if !self.composer.is_empty() {
                    let text = self.composer.trim().to_string();
                    if text.starts_with("/export") {
                        self.execute_slash_command(&text);
                    } else {
                        let prompt = self.composer.clone();
                        self.dispatch_private_send(prompt);
                    }
                }
            }
            KeyCode::Char(ch) if !ctrl && !alt => self.insert_char(ch),
            KeyCode::Backspace => {
                self.composer_backspace();
            }
            KeyCode::Tab => {
                let len = self.with_private_timeline(|items| items.len());
                if len > 0 {
                    self.focus = Focus::Stream;
                    self.private.stream_focus = Some(len - 1);
                }
            }
            _ => {}
        }
    }

    fn key_private_stream(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Esc || key.code == KeyCode::Tab {
            self.focus = Focus::Composer;
            self.private.stream_focus = None;
            self.work.t6.private_inner_scroll = 0;
            return;
        }
        let (len, current, kind) = self.with_private_timeline(|items| {
            if items.is_empty() {
                return (0, 0, None);
            }
            let current = self
                .private
                .stream_focus
                .unwrap_or(items.len() - 1)
                .min(items.len() - 1);
            let kind = match &items[current].kind {
                ItemKind::Approval(id) => Some(id.clone()),
                _ => None,
            };
            (items.len(), current, kind)
        });
        if len == 0 {
            return;
        }
        if let Some(id) = kind {
            let items = self.private_timeline();
            self.key_private_approval(key, &id, &items, current);
        } else {
            self.key_private_block(key, current, len);
        }
    }

    fn key_private_approval(
        &mut self,
        key: KeyEvent,
        id: &str,
        items: &[crate::transcript::Item],
        current: usize,
    ) {
        if self.move_approval_focus(key, items, current, true) {
            return;
        }
        match key.code {
            KeyCode::Char('a') => self.dispatch_decide_approval(id, "approve_once"),
            KeyCode::Char('c') => self.dispatch_decide_approval(id, "approve_class"),
            KeyCode::Char('d') => self.dispatch_decide_approval(id, "deny"),
            KeyCode::Char('v') => self.open_approval_record(id),
            KeyCode::Char('r') => self.set_notice(
                "receipts are not kept for a private run; approval content is dropped when the run ends",
            ),
            KeyCode::Enter => {}
            _ => {}
        }
    }

    fn key_private_block(&mut self, key: KeyEvent, current: usize, len: usize) {
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => self.private_step(current, 1),
            KeyCode::Char('k') | KeyCode::Up => self.private_step(current, -1),
            KeyCode::Char('g') | KeyCode::End => {
                let target = self.private_edge(len, true);
                self.private.stream_focus = Some(target);
                self.work.t6.private_inner_scroll = 0;
            }
            KeyCode::Char('G') | KeyCode::Home => {
                let target = self.private_edge(len, false);
                self.private.stream_focus = Some(target);
                self.work.t6.private_inner_scroll = 0;
            }
            KeyCode::PageUp => self.private_page(current, -5),
            KeyCode::PageDown => self.private_page(current, 5),
            KeyCode::Char('x') | KeyCode::Enter | KeyCode::Char('o') => {
                self.private_toggle(current);
            }
            KeyCode::Char('s') => self.private_cancel_run(),
            _ => {}
        }
    }

    fn private_step(&mut self, current: usize, delta: isize) {
        let (next, inner) = self.with_private_timeline(|items| {
            super::stream_nav::plan_step_or_scroll(self, items, current, delta, true)
        });
        self.private.stream_focus = Some(next);
        if let Some(value) = inner {
            self.work.t6.private_inner_scroll = value;
        }
    }

    fn private_page(&mut self, current: usize, delta: isize) {
        let target = self.with_private_timeline(|items| {
            super::stream_nav::step(self, items, current, delta, true)
        });
        self.private.stream_focus = Some(target);
        self.work.t6.private_inner_scroll = 0;
    }

    fn private_edge(&self, len: usize, newest: bool) -> usize {
        if !self.compact_density() {
            return if newest { len.saturating_sub(1) } else { 0 };
        }
        self.with_private_timeline(|items| super::stream_nav::edge(self, items, newest, true))
    }

    fn private_toggle(&mut self, current: usize) {
        if !self.compact_density() {
            toggle_private_set(&mut self.private.collapsed, current);
            return;
        }
        let terminal = crate::transcript::is_terminal_state(self.private.state());
        let key = self.with_private_timeline(|items| {
            crate::ui::transcript::group_for_index(items, current, true, terminal)
                .map(|(key, _)| key)
                .unwrap_or(current)
        });
        toggle_private_set(&mut self.private.expanded, key);
    }

    fn private_cancel_run(&mut self) {
        let Some(run_id) = self.private.active_run().map(|run| run.id.clone()) else {
            return;
        };
        if let Some(tx) = &self.worker_tx {
            self.private.cancel_requested = true;
            let _ = tx.send(crate::events::WorkerCommand::CancelRun { run_id });
            self.set_notice("stopping the private run");
        }
    }
}

fn toggle_private_set(set: &mut std::collections::HashSet<usize>, key: usize) {
    if !set.insert(key) {
        set.remove(&key);
    }
}
