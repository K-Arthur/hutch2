//! Keys on an open conversation: the composer, the member menu, marking
//! messages for a hand-off, slash actions and stopping running turns.
use crossterm::event::{KeyCode, KeyEvent};
use serde_json::json;

use super::compose::{self, Composed};
use super::dialog::{ConfirmAction, Dialog, Form, FormPurpose};
use super::keys::step;
use super::{AbcCommand, new_key};
use crate::app::{App, Screen};

impl App {
    pub fn key_conversation(&mut self, key: KeyEvent, ctrl: bool, alt: bool) {
        if self.abc_dialog_key(key) {
            return;
        }
        let Some(open) = self.work.abc.open.as_ref() else {
            if key.code == KeyCode::Esc {
                self.close_conversation();
            }
            return;
        };
        if open.conversation.archived {
            match key.code {
                KeyCode::Char('r') => self.patch_open(json!({ "archived": false })),
                KeyCode::Esc => self.close_conversation(),
                _ => self.scroll_key(key.code),
            }
            return;
        }
        if alt && self.alt_key(key.code) {
            return;
        }
        if self.mention_key(key.code) {
            return;
        }
        if ctrl {
            if matches!(key.code, KeyCode::Char('u')) {
                self.draft_mut(String::clear);
            }
            return;
        }
        self.composer_key(key.code);
    }

    fn draft_mut(&mut self, change: impl FnOnce(&mut String)) {
        if let Some(open) = self.work.abc.open.as_mut() {
            change(&mut open.draft);
            open.mention = 0;
        }
    }

    fn alt_key(&mut self, code: KeyCode) -> bool {
        let Some(open) = self.work.abc.open.as_mut() else {
            return false;
        };
        let count = open.messages.len();
        match code {
            KeyCode::Up => {
                open.cursor = Some(
                    open.cursor
                        .map_or(count.saturating_sub(1), |at| at.saturating_sub(1)),
                );
            }
            KeyCode::Down => {
                open.cursor = open.cursor.map(|at| step(at, count, 1));
            }
            KeyCode::Char('p') => {
                let parent = open.conversation.parent_id.clone();
                match parent {
                    Some(parent) => self.open_conversation(&parent, Screen::Conversations),
                    None => self.set_notice("this conversation did not start from a hand-off"),
                }
            }
            _ => return false,
        }
        true
    }

    /// Up, down, tab and enter choose from the member menu while an `@` word is typed.
    fn mention_key(&mut self, code: KeyCode) -> bool {
        let members = self.open_members();
        let Some(open) = self.work.abc.open.as_mut() else {
            return false;
        };
        let Some(query) = compose::mention_query(&open.draft) else {
            return false;
        };
        let matches = compose::mention_matches(query, &members);
        // A word that already names a member exactly leaves enter to send.
        let exact = matches
            .iter()
            .any(|agent| agent.id.eq_ignore_ascii_case(query));
        if matches.is_empty() || (exact && code == KeyCode::Enter) {
            return false;
        }
        match code {
            KeyCode::Up => open.mention = open.mention.saturating_sub(1),
            KeyCode::Down => open.mention = step(open.mention, matches.len(), 1),
            KeyCode::Tab | KeyCode::Enter => {
                let chosen = matches[open.mention.min(matches.len() - 1)].id.clone();
                open.draft = compose::complete(&open.draft, &chosen);
                open.mention = 0;
            }
            _ => return false,
        }
        true
    }

    fn composer_key(&mut self, code: KeyCode) {
        let (empty, marked, running) = match self.work.abc.open.as_ref() {
            Some(open) => (
                open.draft.is_empty(),
                !open.marked.is_empty(),
                open.running(),
            ),
            None => return,
        };
        match code {
            KeyCode::Esc if marked => {
                if let Some(open) = self.work.abc.open.as_mut() {
                    open.marked.clear();
                }
            }
            KeyCode::Esc if !empty => self.draft_mut(String::clear),
            KeyCode::Esc if running => self.stop_open_turns(),
            KeyCode::Esc => self.close_conversation(),
            KeyCode::Char(' ') if empty => self.toggle_mark(),
            KeyCode::Char(ch) => self.draft_mut(|draft| draft.push(ch)),
            KeyCode::Backspace => self.draft_mut(|draft| {
                draft.pop();
            }),
            KeyCode::Enter => self.submit_draft(),
            other => self.scroll_key(other),
        }
    }

    fn scroll_key(&mut self, code: KeyCode) {
        let Some(open) = self.work.abc.open.as_mut() else {
            return;
        };
        let count = open.messages.len();
        match code {
            KeyCode::PageUp => {
                open.cursor = Some(
                    open.cursor
                        .map_or(count.saturating_sub(5), |at| at.saturating_sub(5)),
                )
            }
            KeyCode::PageDown => open.cursor = open.cursor.map(|at| step(at, count, 5)),
            KeyCode::End => open.cursor = None,
            _ => {}
        }
    }

    fn toggle_mark(&mut self) {
        let Some(open) = self.work.abc.open.as_mut() else {
            return;
        };
        let Some(message) = open.cursor.and_then(|at| open.messages.get(at)) else {
            self.set_notice("pick a message with alt+up first, then space marks it");
            return;
        };
        let id = message.id.clone();
        if !open.marked.remove(&id) {
            if open.marked.len() >= 20 {
                self.set_notice("a hand-off carries at most 20 messages");
                return;
            }
            open.marked.insert(id);
        }
    }

    fn submit_draft(&mut self) {
        let Some(open) = self.work.abc.open.as_ref() else {
            return;
        };
        let draft = open.draft.clone();
        let id = open.conversation.id.clone();
        let agents: Vec<_> = self.work.abc.agents.clone();
        let composed = match compose::parse(&draft, &agents) {
            Ok(composed) => composed,
            Err(message) => {
                self.set_notice(message);
                return;
            }
        };
        let clear = !matches!(composed, Composed::Message(_) | Composed::Handoff { .. });
        self.run_composed(&id, composed);
        if clear {
            self.draft_mut(String::clear);
        }
    }

    fn run_composed(&mut self, id: &str, composed: Composed) {
        let id = id.to_string();
        match composed {
            Composed::Message(text) => self.post_open(text),
            Composed::Handoff { agent_id, task } => self.handoff_open(agent_id, task),
            Composed::Add(agent_id) => self.abc_send(AbcCommand::AddMember {
                id,
                agent_id,
                key: new_key("member"),
            }),
            Composed::Remove(agent_id) => self.abc_send(AbcCommand::RemoveMember {
                id,
                agent_id,
                key: new_key("member"),
            }),
            Composed::Lead(agent_id) => self.patch_open(json!({ "lead_agent_id": agent_id })),
            Composed::Answers(rule) => self.patch_open(json!({ "mention_rule": rule })),
            Composed::Rename(title) if title.is_empty() => self.open_rename(),
            Composed::Rename(title) => self.patch_open(json!({ "title": title })),
            Composed::Archive => {
                let text = "Archive this conversation? Its running turns stop, waiting ones are dropped and its engine sessions close. It stays readable, and r restores it.".to_string();
                self.work.abc.dialog = Some(Dialog::Confirm {
                    text,
                    action: ConfirmAction::ArchiveConversation { id },
                });
            }
            Composed::Stop => self.stop_open_turns(),
        }
    }

    pub fn open_rename(&mut self) {
        if let Some(open) = &self.work.abc.open {
            let form = Form::new(
                FormPurpose::Rename {
                    id: open.conversation.id.clone(),
                },
                "Rename",
                &[("TITLE", open.conversation.title.as_str())],
            );
            self.work.abc.dialog = Some(Dialog::Form(form));
        }
    }
}
