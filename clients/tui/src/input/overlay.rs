use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::{App, Focus, Overlay, Screen};
use crate::ui::overlays::{GO_TO_ENTRIES, HELP_ENTRIES};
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
        match self.overlay.clone() {
            Overlay::None => {}
            Overlay::Help => self.help_overlay_key(key),
            Overlay::Palette { filter, selected } => {
                self.palette_overlay_key(key, filter, selected)
            }
            Overlay::Switcher { selected } => self.switcher_overlay_key(key, selected),
            Overlay::Spend { scroll, form } => self.spend_overlay_key(key, scroll, form),
            Overlay::GoTo { selected } => self.go_to_overlay_key(key, selected),
            Overlay::Record {
                approval_id,
                scroll,
            } => self.scroll_record_overlay(key, approval_id, scroll),
            Overlay::RuleEdit(edit) => self.rule_edit_overlay_key(key, edit),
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
        }
    }

    fn help_overlay_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Esc
            || (key.modifiers.contains(KeyModifiers::CONTROL)
                && matches!(key.code, KeyCode::Char('/')))
        {
            self.overlay = Overlay::None;
            return;
        }
        if key.code == KeyCode::Char('q') && key.modifiers.is_empty() {
            self.quit_requested = true;
            return;
        }
        if let Some(op) = scroll_op(&key) {
            let next = adjust(self.work.help_scroll, op);
            self.work.help_scroll = next.min(HELP_ENTRIES.len().saturating_sub(1));
        }
    }

    fn palette_overlay_key(&mut self, key: KeyEvent, mut filter: String, mut selected: usize) {
        match key.code {
            KeyCode::Esc => self.overlay = Overlay::None,
            KeyCode::Enter => {
                let entries = self.palette_entries(&filter);
                if let Some((_, action)) = entries
                    .get(selected.min(entries.len().saturating_sub(1)))
                    .cloned()
                {
                    self.overlay = Overlay::None;
                    self.run_palette_action(action);
                    return;
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let len = self.palette_entries(&filter).len();
                if len > 0 {
                    selected = (selected + 1).min(len - 1);
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                selected = selected.saturating_sub(1);
            }
            KeyCode::Backspace => {
                filter.pop();
                selected = 0;
            }
            KeyCode::Char('q') if filter.is_empty() && key.modifiers.is_empty() => {
                self.quit_requested = true;
            }
            KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                filter.push(ch);
                selected = 0;
            }
            _ => {}
        }
        if !matches!(self.overlay, Overlay::None) {
            self.overlay = Overlay::Palette { filter, selected };
        }
    }

    fn switcher_overlay_key(&mut self, key: KeyEvent, mut selected: usize) {
        match key.code {
            KeyCode::Esc => self.overlay = Overlay::None,
            KeyCode::Down | KeyCode::Char('j') => selected += 1,
            KeyCode::Up | KeyCode::Char('k') => selected = selected.saturating_sub(1),
            KeyCode::Enter => {
                self.screen = Screen::Chat;
                self.focus = Focus::Composer;
                self.overlay = Overlay::None;
            }
            _ => {}
        }
        if !matches!(self.overlay, Overlay::None) {
            self.overlay = Overlay::Switcher { selected };
        }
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

    fn go_to_overlay_key(&mut self, key: KeyEvent, mut selected: usize) {
        match key.code {
            KeyCode::Esc => {
                self.overlay = Overlay::None;
                return;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                selected = (selected + 1).min(GO_TO_ENTRIES.len() - 1);
            }
            KeyCode::Up | KeyCode::Char('k') => selected = selected.saturating_sub(1),
            KeyCode::Enter => {
                self.choose_go_to(selected);
                return;
            }
            KeyCode::Char('1'..='5') => {
                if let KeyCode::Char(ch) = key.code {
                    let index = ch.to_digit(10).unwrap_or(1) as usize - 1;
                    self.choose_go_to(index);
                }
                return;
            }
            KeyCode::Char(ch) => {
                let index = match ch.to_ascii_lowercase() {
                    'f' => Some(0),
                    'a' => Some(1),
                    's' => Some(2),
                    'r' => Some(3),
                    'l' => Some(4),
                    _ => None,
                };
                if let Some(index) = index {
                    self.choose_go_to(index);
                    return;
                }
            }
            _ => {}
        }
        self.overlay = Overlay::GoTo { selected };
    }

    fn choose_go_to(&mut self, index: usize) {
        let Some((_, label)) = GO_TO_ENTRIES.get(index) else {
            return;
        };
        if *label == "Activity" {
            self.open_activity();
        } else {
            self.overlay = Overlay::None;
            self.set_notice(format!("{label} arrives with the navigation slice (T3/T5)"));
        }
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
