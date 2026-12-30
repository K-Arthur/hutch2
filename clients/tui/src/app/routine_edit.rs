//! The routine editor overlay: `n` and `e` on the Routines screen open it,
//! ctrl+o asks the daemon for the next times, ctrl+s saves.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::Value;

use crate::api_work::change_key;
use crate::app::App;
use crate::events::WorkerCommand;
use crate::model::Problem;
use crate::work::Overlay;
use crate::work::routines::editor::FIELDS;
use crate::work::routines::{RoutineEdit, file_id};

impl App {
    pub fn open_new_routine(&mut self) {
        let selected = self
            .work
            .routines
            .get(self.work.routines_selected)
            .map(|row| row.bot_id.clone());
        let configured = |id: &str| self.bots.iter().any(|bot| bot.id == id && bot.configured);
        let agent = selected.filter(|id| configured(id)).or_else(|| {
            self.bots
                .iter()
                .find(|bot| bot.configured)
                .map(|bot| bot.id.clone())
        });
        let Some(agent) = agent else {
            self.set_notice("set up an assistant first; a routine runs as one");
            return;
        };
        self.overlay = Overlay::RoutineEdit(RoutineEdit::new(&agent));
        self.dirty = true;
    }

    pub fn open_edit_routine(&mut self) {
        let Some(row) = self.work.routines.get(self.work.routines_selected).cloned() else {
            self.set_notice("no routine selected");
            return;
        };
        let Some(id) = file_id(&row) else {
            self.set_notice(
                "this schedule belongs to the assistant; open the assistant to change it",
            );
            return;
        };
        let Some(file) = self.work.routine_files.iter().find(|file| file.id == id) else {
            self.set_notice("this routine is no longer listed; reload the screen");
            return;
        };
        self.overlay = Overlay::RoutineEdit(RoutineEdit::from_raw(&file.raw));
        self.dirty = true;
    }

    pub(crate) fn routine_edit_key(&mut self, key: KeyEvent, mut edit: RoutineEdit) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => {
                self.overlay = Overlay::None;
                self.dirty = true;
                return;
            }
            KeyCode::Char('s') if ctrl => return self.send_routine_edit(edit, true),
            KeyCode::Char('o') if ctrl => return self.send_routine_edit(edit, false),
            KeyCode::Tab => edit.field = next_field(&edit, 1),
            KeyCode::BackTab => edit.field = next_field(&edit, -1),
            KeyCode::Left | KeyCode::Right | KeyCode::Char(' ') if edit.field == 2 => {
                let step = if key.code == KeyCode::Left { -1 } else { 1 };
                self.cycle_routine_agent(&mut edit, step);
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Char(' ') if edit.field == 3 => {
                edit.cycle_kind(if key.code == KeyCode::Left { -1 } else { 1 });
                edit.preview = None;
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Char(' ') if edit.field == 16 => {
                edit.overlap_skip = !edit.overlap_skip;
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Char(' ') if edit.field == 17 => {
                edit.missed_skip = !edit.missed_skip;
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Char(' ') if edit.field == 18 => {
                edit.delivery_feed = !edit.delivery_feed;
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Char(' ') if edit.field == 19 => {
                edit.delivery_conversation = !edit.delivery_conversation;
            }
            KeyCode::Backspace => {
                if let Some(text) = edit.focused_text() {
                    text.pop();
                }
            }
            KeyCode::Char(ch) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
                if let Some(text) = edit.focused_text() {
                    text.push(ch);
                }
            }
            _ => {}
        }
        edit.error = None;
        self.overlay = Overlay::RoutineEdit(edit);
        self.dirty = true;
    }

    fn cycle_routine_agent(&self, edit: &mut RoutineEdit, step: isize) {
        let ids: Vec<&str> = self
            .bots
            .iter()
            .filter(|bot| bot.configured)
            .map(|bot| bot.id.as_str())
            .collect();
        if ids.is_empty() {
            return;
        }
        let at = ids.iter().position(|id| *id == edit.agent).unwrap_or(0) as isize;
        let next = (at + step).rem_euclid(ids.len() as isize) as usize;
        edit.agent = ids[next].to_string();
    }

    fn send_routine_edit(&mut self, mut edit: RoutineEdit, save: bool) {
        let raw = self
            .work
            .routine_files
            .iter()
            .find(|file| file.id == edit.id)
            .map(|file| file.raw.clone());
        let body = match edit.body(raw.as_ref()) {
            Ok(body) => body,
            Err(error) => {
                edit.error = Some(error);
                self.overlay = Overlay::RoutineEdit(edit);
                self.dirty = true;
                return;
            }
        };
        let command = if save {
            WorkerCommand::SaveRoutine {
                key: change_key("routine-save", edit.id.trim()),
                id: edit.id.trim().to_string(),
                create: !edit.existing,
                body,
            }
        } else {
            WorkerCommand::PreviewRoutine { body }
        };
        let sent = self
            .worker_tx
            .as_ref()
            .is_some_and(|tx| tx.send(command).is_ok());
        if !sent {
            edit.error = Some("daemon worker is not running; nothing was sent".to_string());
        }
        self.overlay = Overlay::RoutineEdit(edit);
        self.dirty = true;
    }

    pub(crate) fn apply_routine_saved(&mut self, result: Result<Value, Problem>) {
        let Overlay::RoutineEdit(mut edit) = self.overlay.clone() else {
            if let Err(problem) = result {
                self.set_notice(format!("routine not saved: {}", problem.text()));
            }
            return;
        };
        match result {
            Ok(_) => {
                self.overlay = Overlay::None;
                let id = edit.id.trim().to_string();
                self.set_notice(if edit.existing {
                    format!("saved {id}")
                } else {
                    format!("saved {id}; it is off until you turn it on with space")
                });
            }
            Err(problem) => {
                edit.error = Some(problem.text());
                self.overlay = Overlay::RoutineEdit(edit);
            }
        }
        self.dirty = true;
    }

    pub(crate) fn apply_routine_preview(&mut self, result: Result<Value, Problem>) {
        let Overlay::RoutineEdit(mut edit) = self.overlay.clone() else {
            return;
        };
        match result {
            Ok(body) => {
                let times: Vec<&str> = body
                    .get("next")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                edit.preview = Some(if times.is_empty() {
                    "no upcoming time (manual, or a time already past)".to_string()
                } else {
                    times.join(" · ")
                });
            }
            Err(problem) => edit.error = Some(problem.text()),
        }
        self.overlay = Overlay::RoutineEdit(edit);
        self.dirty = true;
    }
}

/// Tab skips the id once a routine exists and the schedule fields its kind
/// does not use.
fn next_field(edit: &RoutineEdit, step: isize) -> usize {
    let (first, second) = edit.labels();
    let mut field = edit.field as isize;
    for _ in 0..FIELDS {
        field = (field + step).rem_euclid(FIELDS as isize);
        let skip = (field == 0 && edit.existing)
            || (field == 4 && first.is_none())
            || (field == 5 && second.is_none());
        if !skip {
            break;
        }
    }
    field as usize
}
