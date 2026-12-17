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
                    let prompt = self.composer.clone();
                    self.dispatch_private_send(prompt);
                }
            }
            KeyCode::Char(ch) if !ctrl && !alt => self.insert_char(ch),
            KeyCode::Backspace => {
                self.composer_backspace();
            }
            KeyCode::Tab => {
                let items = self.private_timeline();
                if !items.is_empty() {
                    self.focus = Focus::Stream;
                    self.private.stream_focus = Some(items.len() - 1);
                }
            }
            _ => {}
        }
    }

    fn key_private_stream(&mut self, key: KeyEvent) {
        let items = self.private_timeline();
        let len = items.len();
        if key.code == KeyCode::Esc || key.code == KeyCode::Tab {
            self.focus = Focus::Composer;
            self.private.stream_focus = None;
            self.work.t6.private_inner_scroll = 0;
            return;
        }
        if len == 0 {
            return;
        }
        let current = self.private.stream_focus.unwrap_or(len - 1).min(len - 1);
        let kind = items[current].kind.clone();
        match kind {
            ItemKind::Approval(id) => self.key_private_approval(key, &id, &items, current),
            _ => self.key_private_block(key, &items, current),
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

    fn key_private_block(
        &mut self,
        key: KeyEvent,
        items: &[crate::transcript::Item],
        current: usize,
    ) {
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.private.stream_focus = Some(super::stream_nav::step_or_scroll(
                    self, items, current, 1, true,
                ));
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.private.stream_focus = Some(super::stream_nav::step_or_scroll(
                    self, items, current, -1, true,
                ));
            }
            KeyCode::Char('g') | KeyCode::End => {
                self.private.stream_focus = Some(super::stream_nav::edge(self, items, true, true));
                self.work.t6.private_inner_scroll = 0;
            }
            KeyCode::Char('G') | KeyCode::Home => {
                self.private.stream_focus = Some(super::stream_nav::edge(self, items, false, true));
                self.work.t6.private_inner_scroll = 0;
            }
            KeyCode::PageUp => {
                self.private.stream_focus =
                    Some(super::stream_nav::step(self, items, current, -5, true));
                self.work.t6.private_inner_scroll = 0;
            }
            KeyCode::PageDown => {
                self.private.stream_focus =
                    Some(super::stream_nav::step(self, items, current, 5, true));
                self.work.t6.private_inner_scroll = 0;
            }
            KeyCode::Char('x') | KeyCode::Enter | KeyCode::Char('o') => {
                super::stream_nav::toggle(self, items, current, true);
            }
            KeyCode::Char('s') => self.private_cancel_run(),
            _ => {}
        }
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
