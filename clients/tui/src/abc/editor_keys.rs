//! Keys and answers for the agent instruction editor (screens 66 and 67).
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::Value;

use super::editor::{AgentEditor, EditorPart};
use super::model::AgentRow;
use super::{AbcCommand, new_key};
use crate::app::{App, Screen};
use crate::model::Problem;

const DISCARD: &str = "You have unsaved edits · esc again to discard them · ctrl+s saves";

fn plain(key: &KeyEvent) -> bool {
    !key.modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
}

impl App {
    /// `e` on the roster: read the agent fresh, then edit it.
    pub(crate) fn open_agent_editor(&mut self, id: &str) {
        self.work.abc.editor = Some(AgentEditor::loading(id));
        self.screen = Screen::AgentInstructions;
        self.abc_send(AbcCommand::LoadAgent { id: id.to_string() });
    }

    pub(crate) fn key_agent_editor(&mut self, key: KeyEvent) {
        let Some(editor) = self.work.abc.editor.as_mut() else {
            self.screen = Screen::Assistants;
            return;
        };
        let armed = std::mem::take(&mut editor.discard_armed);
        if key.code == KeyCode::Esc {
            if editor.dirty() && !armed {
                editor.discard_armed = true;
                return;
            }
            self.close_agent_editor(false);
            return;
        }
        let save = key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('s' | 'S'));
        match (key.code, editor.part) {
            _ if save => self.save_agent_editor(),
            (KeyCode::Tab, part) => editor.part = part.next(true),
            (KeyCode::BackTab, part) => editor.part = part.next(false),
            (KeyCode::Enter, EditorPart::Job) => self.save_agent_editor(),
            (_, EditorPart::Job) => job_key(editor, key),
            (_, EditorPart::Instructions) => instructions_key(editor, key),
            (_, EditorPart::Delegates) => {
                let agents = self.work.abc.agents.clone();
                delegates_key(editor, key, &agents);
            }
        }
    }

    fn save_agent_editor(&mut self) {
        let Some(editor) = self.work.abc.editor.as_mut() else {
            return;
        };
        if editor.saving {
            return;
        }
        let Some(changes) = editor.changes() else {
            editor.error = Some(match &editor.load_error {
                Some(error) => format!("{error}; nothing can be saved"),
                None => "still loading the agent; nothing was sent".to_string(),
            });
            return;
        };
        if changes.is_empty() {
            editor.error = Some("nothing changed; nothing was sent".to_string());
            return;
        }
        editor.saving = true;
        editor.error = None;
        let command = AbcCommand::SaveAgent {
            id: editor.agent_id.clone(),
            body: Value::Object(changes),
            key: new_key("agent-edit"),
        };
        self.abc_send(command);
    }

    fn close_agent_editor(&mut self, saved: bool) {
        let dirty = self.work.abc.editor.take().is_some_and(|e| e.dirty());
        self.screen = Screen::Assistants;
        if dirty && !saved {
            self.set_notice("instructions closed; nothing was saved");
        }
    }

    pub(crate) fn abc_agent_loaded(&mut self, result: Result<AgentRow, Problem>) {
        let Some(editor) = self.work.abc.editor.as_mut() else {
            return;
        };
        match result {
            Ok(row) if row.id == editor.agent_id && editor.original.is_none() => editor.load(row),
            Ok(_) => {}
            Err(problem) => editor.load_error = Some(problem.message),
        }
    }

    pub(crate) fn abc_agent_saved(&mut self, result: Result<AgentRow, Problem>) {
        match result {
            Ok(row) => {
                let label = row.label().to_string();
                if let Some(agent) = self.work.abc.agents.iter_mut().find(|a| a.id == row.id) {
                    *agent = row.clone();
                }
                let open = self.work.abc.editor.as_ref().map(|e| e.agent_id.clone());
                if open.as_deref() == Some(row.id.as_str()) {
                    self.close_agent_editor(true);
                }
                self.set_notice(format!("{label} saved"));
                self.refresh_agents();
            }
            Err(problem) => match self.work.abc.editor.as_mut() {
                Some(editor) => {
                    editor.saving = false;
                    editor.error = Some(format!("Not saved: {}", problem.message));
                }
                None => self.set_notice(format!("not saved: {}", problem.text())),
            },
        }
    }

    pub(crate) fn agent_editor_prompt(&self) -> Option<&'static str> {
        let editor = self.work.abc.editor.as_ref()?;
        editor.discard_armed.then_some(DISCARD)
    }
}

fn job_key(editor: &mut AgentEditor, key: KeyEvent) {
    match key.code {
        KeyCode::Backspace => {
            editor.job.pop();
        }
        KeyCode::Char(ch) if plain(&key) && !ch.is_control() => editor.job.push(ch),
        _ => {}
    }
}

fn instructions_key(editor: &mut AgentEditor, key: KeyEvent) {
    let draft = &mut editor.persona;
    let control = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Enter => draft.insert_char('\n'),
        KeyCode::Left => draft.move_left(),
        KeyCode::Right => draft.move_right(),
        KeyCode::Up => draft.move_line(-1),
        KeyCode::Down => draft.move_line(1),
        KeyCode::Home if control => draft.cursor = 0,
        KeyCode::End if control => draft.cursor = draft.content.chars().count(),
        KeyCode::Home => draft.line_start(),
        KeyCode::End => draft.line_end(),
        KeyCode::Backspace => draft.backspace(),
        KeyCode::Delete => draft.delete(),
        KeyCode::Char(ch) if plain(&key) && !ch.is_control() => draft.insert_char(ch),
        _ => {}
    }
}

fn delegates_key(editor: &mut AgentEditor, key: KeyEvent, agents: &[AgentRow]) {
    let count = editor.choices(agents).len();
    match key.code {
        KeyCode::Down | KeyCode::Char('j') if count > 0 => {
            editor.selected = (editor.selected + 1).min(count - 1);
        }
        KeyCode::Up | KeyCode::Char('k') => editor.selected = editor.selected.saturating_sub(1),
        KeyCode::Char(' ') | KeyCode::Enter => editor.toggle(agents),
        _ => {}
    }
}

/// Pasted text goes into the part that has focus.
pub(crate) fn paste_into(editor: &mut AgentEditor, text: &str) {
    match editor.part {
        EditorPart::Job => editor.job.push_str(&text.replace(['\n', '\r'], " ")),
        EditorPart::Instructions => editor.persona.insert_str(&text.replace('\r', "")),
        EditorPart::Delegates => {}
    }
}
