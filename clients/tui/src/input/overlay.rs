use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::{App, Overlay};
use crate::work::state::CapsEdit;

#[derive(Clone, Copy)]
enum ScrollOp {
    Up,
    Down,
    PageUp,
    PageDown,
    Top,
    Bottom,
}

fn scroll_op(key: &KeyEvent) -> Option<ScrollOp> {
    match key.code {
        KeyCode::Char('k') | KeyCode::Up => Some(ScrollOp::Up),
        KeyCode::Char('j') | KeyCode::Down => Some(ScrollOp::Down),
        KeyCode::PageUp => Some(ScrollOp::PageUp),
        KeyCode::PageDown => Some(ScrollOp::PageDown),
        KeyCode::Char('G') | KeyCode::Home => Some(ScrollOp::Top),
        KeyCode::Char('g') | KeyCode::End => Some(ScrollOp::Bottom),
        _ => None,
    }
}

fn adjust(scroll: usize, op: ScrollOp) -> usize {
    match op {
        ScrollOp::Up => scroll.saturating_sub(1),
        ScrollOp::Down => scroll.saturating_add(1),
        ScrollOp::PageUp => scroll.saturating_sub(6),
        ScrollOp::PageDown => scroll.saturating_add(6),
        ScrollOp::Top => 0,
        ScrollOp::Bottom => usize::MAX / 4,
    }
}

impl App {
    pub(super) fn overlay_key(&mut self, key: KeyEvent) {
        if matches!(
            self.overlay,
            Overlay::ProviderKey { .. } | Overlay::ComputerSite { .. }
        ) {
            self.text_overlay_key(key);
            return;
        }
        if self.overlay_scroll_key(key) {
            return;
        }
        match self.overlay.clone() {
            Overlay::None => {}
            Overlay::Palette { filter, selected } => {
                self.palette_overlay_key(key, filter, selected)
            }
            Overlay::Switcher { filter, selected } => {
                self.switcher_overlay_key(key, filter, selected)
            }
            Overlay::NewChat { selected } => self.new_chat_overlay_key(key, selected),
            Overlay::Actions { selected } => self.actions_overlay_key(key, selected),
            Overlay::ModelPicker {
                filter,
                selected,
                for_next_run,
            } => self.model_picker_overlay_key(key, filter, selected, for_next_run),
            Overlay::PostureSwitcher { selected } => {
                self.posture_switcher_overlay_key(key, selected)
            }
            Overlay::NewBot {
                name,
                role,
                face_index,
                field,
                error,
            } => self.new_bot_overlay_key(key, name, role, face_index, field, error),
            Overlay::FeedEditor {
                content,
                label,
                cursor,
                field,
                version_selected,
                error,
            } => self.feed_editor_overlay_key(
                key,
                content,
                label,
                cursor,
                field,
                version_selected,
                error,
            ),
            Overlay::PrivateModelPicker { filter, selected } => {
                self.private_model_picker_overlay_key(key, filter, selected)
            }
            Overlay::Engine { selected } => self.engine_overlay_key(key, selected),
            _ => {}
        }
    }

    fn text_overlay_key(&mut self, key: KeyEvent) {
        match self.overlay.clone() {
            Overlay::ProviderKey {
                provider,
                input,
                error,
            } => self.provider_key_overlay_key(key, provider, input, error),
            Overlay::ComputerSite {
                agent,
                value,
                include_subdomains,
                error,
            } => self.computer_site_overlay_key(key, agent, value, include_subdomains, error),
            _ => {}
        }
    }

    fn overlay_scroll_key(&mut self, key: KeyEvent) -> bool {
        match self.overlay.clone() {
            Overlay::Help => self.help_overlay_key(key),
            Overlay::Spend { scroll, form } => self.spend_overlay_key(key, scroll, form),
            Overlay::GoTo { selected } => self.go_to_overlay_key(key, selected),
            Overlay::HandoffItems { chat_id, scroll } => {
                self.handoff_overlay_key(key, chat_id, scroll)
            }
            Overlay::Memory { index, scroll } => self.memory_overlay_key(key, index, scroll),
            Overlay::Record {
                approval_id,
                scroll,
            } => self.scroll_record_overlay(key, approval_id, scroll),
            Overlay::RuleEdit(edit) => self.rule_edit_overlay_key(key, edit),
            Overlay::RoutineEdit(edit) => self.routine_edit_key(key, edit),
            Overlay::RunRecord { run_id, scroll } => {
                self.scroll_run_record_overlay(key, run_id, scroll)
            }
            Overlay::Receipt {
                run_id,
                receipt_id,
                scroll,
            } => self.scroll_receipt_overlay(key, run_id, receipt_id, scroll),
            Overlay::FullDiff { run_id, scroll } => {
                self.scroll_full_diff_overlay(key, run_id, scroll)
            }
            Overlay::Source {
                title,
                lines,
                scroll,
            } => self.scroll_source_overlay(key, title, lines, scroll),
            Overlay::Deliverable { index, scroll } => {
                self.scroll_deliverable_overlay(key, index, scroll)
            }
            _ => return false,
        }
        true
    }

    fn spend_overlay_key(&mut self, key: KeyEvent, scroll: usize, form: Option<CapsEdit>) {
        if let Some(mut form) = form {
            self.spend_form_key(key, scroll, &mut form);
            return;
        }
        match key.code {
            KeyCode::Esc => self.overlay = Overlay::None,
            KeyCode::Char('e') => self.open_caps_edit(scroll),
            _ => {
                if let Some(op) = scroll_op(&key) {
                    let next = adjust(scroll, op);
                    self.overlay = Overlay::Spend {
                        scroll: next,
                        form: None,
                    };
                }
            }
        }
    }

    fn spend_form_key(&mut self, key: KeyEvent, scroll: usize, form: &mut CapsEdit) {
        match key.code {
            KeyCode::Esc => {
                self.overlay = Overlay::Spend { scroll, form: None };
                return;
            }
            KeyCode::Tab | KeyCode::BackTab => {
                form.field = (form.field + 1) % 2;
            }
            KeyCode::Enter => {
                let submitted = form.clone();
                self.submit_caps_edit(submitted, scroll);
                return;
            }
            KeyCode::Backspace => match form.field {
                0 => {
                    form.per_run.pop();
                }
                _ => {
                    form.per_day.pop();
                }
            },
            KeyCode::Char(ch)
                if !key.modifiers.contains(KeyModifiers::CONTROL)
                    && !key.modifiers.contains(KeyModifiers::ALT)
                    && (ch.is_ascii_digit() || ch == '.') =>
            {
                match form.field {
                    0 => form.per_run.push(ch),
                    _ => form.per_day.push(ch),
                }
            }
            _ => {}
        }
        self.overlay = Overlay::Spend {
            scroll,
            form: Some(form.clone()),
        };
    }

    fn rule_edit_overlay_key(&mut self, key: KeyEvent, mut edit: crate::work::state::RuleEdit) {
        match key.code {
            KeyCode::Esc => {
                self.overlay = Overlay::None;
                return;
            }
            KeyCode::Tab => edit.field = (edit.field + 1) % 4,
            KeyCode::BackTab => edit.field = (edit.field + 3) % 4,
            KeyCode::Enter => {
                self.submit_rule_edit(edit);
                return;
            }
            KeyCode::Left if edit.field == 0 => self.cycle_scope_kind(&mut edit, -1),
            KeyCode::Right if edit.field == 0 => self.cycle_scope_kind(&mut edit, 1),
            KeyCode::Char(' ') if edit.field == 0 => self.cycle_scope_kind(&mut edit, 1),
            KeyCode::Backspace => edit_field_pop(&mut edit),
            KeyCode::Char(ch)
                if !key.modifiers.contains(KeyModifiers::CONTROL)
                    && !key.modifiers.contains(KeyModifiers::ALT)
                    && !ch.is_control() =>
            {
                edit_field_push(&mut edit, ch);
            }
            _ => {}
        }
        edit.error = None;
        self.overlay = Overlay::RuleEdit(edit);
    }

    fn scroll_record_overlay(&mut self, key: KeyEvent, approval_id: String, scroll: usize) {
        if key.code == KeyCode::Esc {
            self.overlay = Overlay::None;
            return;
        }
        if let Some(op) = scroll_op(&key) {
            self.overlay = Overlay::Record {
                approval_id,
                scroll: adjust(scroll, op),
            };
        }
    }

    fn scroll_run_record_overlay(&mut self, key: KeyEvent, run_id: String, scroll: usize) {
        if key.code == KeyCode::Esc {
            self.overlay = Overlay::None;
            return;
        }
        if let Some(op) = scroll_op(&key) {
            self.overlay = Overlay::RunRecord {
                run_id,
                scroll: adjust(scroll, op),
            };
        }
    }

    fn scroll_receipt_overlay(
        &mut self,
        key: KeyEvent,
        run_id: String,
        receipt_id: String,
        scroll: usize,
    ) {
        if key.code == KeyCode::Esc {
            self.overlay = Overlay::None;
            return;
        }
        if let Some(op) = scroll_op(&key) {
            self.overlay = Overlay::Receipt {
                run_id,
                receipt_id,
                scroll: adjust(scroll, op),
            };
        }
    }

    fn scroll_full_diff_overlay(&mut self, key: KeyEvent, run_id: String, scroll: usize) {
        if key.code == KeyCode::Esc {
            self.overlay = Overlay::None;
            return;
        }
        if let Some(op) = scroll_op(&key) {
            self.overlay = Overlay::FullDiff {
                run_id,
                scroll: adjust(scroll, op),
            };
        }
    }

    fn scroll_source_overlay(
        &mut self,
        key: KeyEvent,
        title: String,
        lines: Vec<String>,
        scroll: usize,
    ) {
        if key.code == KeyCode::Esc {
            self.overlay = Overlay::None;
            return;
        }
        if let Some(op) = scroll_op(&key) {
            self.overlay = Overlay::Source {
                title,
                lines,
                scroll: adjust(scroll, op),
            };
        }
    }

    fn scroll_deliverable_overlay(&mut self, key: KeyEvent, index: usize, scroll: usize) {
        if key.code == KeyCode::Esc {
            self.overlay = Overlay::None;
            return;
        }
        if let Some(op) = scroll_op(&key) {
            self.overlay = Overlay::Deliverable {
                index,
                scroll: adjust(scroll, op),
            };
        }
    }
}

fn edit_field_pop(edit: &mut crate::work::state::RuleEdit) {
    match edit.field {
        1 => {
            edit.scope_value.pop();
        }
        2 => {
            edit.expires_at.pop();
        }
        3 => {
            edit.max_uses.pop();
        }
        _ => {}
    }
}

fn edit_field_push(edit: &mut crate::work::state::RuleEdit, ch: char) {
    match edit.field {
        1 => edit.scope_value.push(ch),
        2 => edit.expires_at.push(ch),
        3 if ch.is_ascii_digit() => edit.max_uses.push(ch),
        _ => {}
    }
}
