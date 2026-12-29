//! Keys for the agents, conversations and bot-package screens, as the
//! design's footers and spec frame list them. A dialog, when open, takes
//! every key first.
use crossterm::event::{KeyCode, KeyEvent};
use serde_json::json;

use super::dialog::{ConfirmAction, Dialog, Form, FormPurpose, Pick, PickItem, PickPurpose};
use super::{AbcCommand, new_key};
use crate::app::{App, Screen};

pub(super) fn step(index: usize, count: usize, delta: isize) -> usize {
    if count == 0 {
        return 0;
    }
    (index as isize + delta).clamp(0, count as isize - 1) as usize
}

fn delta(code: KeyCode) -> Option<isize> {
    match code {
        KeyCode::Down | KeyCode::Char('j') => Some(1),
        KeyCode::Up | KeyCode::Char('k') => Some(-1),
        KeyCode::PageDown => Some(5),
        KeyCode::PageUp => Some(-5),
        KeyCode::End => Some(1000),
        KeyCode::Home => Some(-1000),
        _ => None,
    }
}

impl App {
    /// True while a key should go into text rather than act.
    pub fn abc_typing(&self) -> bool {
        let abc = &self.work.abc;
        match &abc.dialog {
            Some(Dialog::Form(_)) => true,
            Some(Dialog::Pick(pick)) => pick.typing,
            Some(_) => false,
            None if self.screen == Screen::AgentInstructions => abc
                .editor
                .as_ref()
                .is_some_and(|editor| editor.part != super::editor::EditorPart::Delegates),
            None => {
                (self.screen == Screen::Conversation
                    && abc
                        .open
                        .as_ref()
                        .is_some_and(|open| !open.conversation.archived))
                    || (self.screen == Screen::Conversations && abc.filtering)
            }
        }
    }

    pub fn abc_paste(&mut self, text: &str) -> bool {
        if self.screen == Screen::AgentInstructions {
            if let Some(editor) = self.work.abc.editor.as_mut() {
                super::editor_keys::paste_into(editor, text);
                self.dirty = true;
            }
            return true;
        }
        let text = text.replace(['\r', '\n'], " ");
        let typing = self.abc_typing();
        match self.work.abc.dialog.as_mut() {
            Some(Dialog::Form(form)) => text.chars().for_each(|ch| form.type_char(ch)),
            Some(Dialog::Pick(pick)) if pick.typing => pick.group_title.push_str(&text),
            Some(_) => {}
            None if self.screen == Screen::Conversation && typing => {
                if let Some(open) = self.work.abc.open.as_mut() {
                    open.draft.push_str(&text);
                }
            }
            None if self.screen == Screen::Conversations && self.work.abc.filtering => {
                self.work.abc.filter.push_str(&text);
            }
            None => return false,
        }
        self.dirty = true;
        true
    }

    /// Roster keys added by the agent lifecycle. False leaves the key to the roster.
    pub fn abc_roster_key(&mut self, key: KeyEvent) -> bool {
        if self.abc_dialog_key(key) {
            return true;
        }
        if self.work.abc.show_archived {
            self.archived_key(key);
            return true;
        }
        let selected = self.bots.get(self.work.roster_selected).cloned();
        match (key.code, selected) {
            (KeyCode::Char('t'), _) => self.open_template_pick(),
            (KeyCode::Char('d'), Some(bot)) => {
                let fields = [
                    ("NEW ID", format!("{}-copy", bot.id)),
                    ("NAME", format!("{} copy", self.bot_label(&bot.id))),
                    ("WORKSPACE", String::new()),
                ];
                let fields: Vec<(&str, &str)> =
                    fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
                let title = format!("Duplicate {}", self.bot_label(&bot.id));
                let form = Form::new(
                    FormPurpose::Clone {
                        source: bot.id.clone(),
                    },
                    &title,
                    &fields,
                );
                self.work.abc.dialog = Some(Dialog::Form(form));
            }
            (KeyCode::Char('x'), Some(bot)) => self.confirm_archive_agent(&bot.id),
            (KeyCode::Char('v'), _) => {
                self.work.abc.show_archived = true;
                self.work.abc.archived_selected = 0;
                self.abc_send(AbcCommand::RefreshAgents { archived: true });
            }
            (KeyCode::Char('m'), Some(bot)) => self.open_direct_with(&bot.id),
            (KeyCode::Char('e'), Some(bot)) => self.open_agent_editor(&bot.id),
            (KeyCode::Char('p'), _) => self.open_packages(),
            _ => return false,
        }
        self.dirty = true;
        true
    }

    fn confirm_archive_agent(&mut self, id: &str) {
        if self.main_bot.as_ref().is_some_and(|main| main.id == id) {
            self.set_notice("the main agent cannot be archived");
            return;
        }
        let name = self.bot_label(id);
        let text = format!(
            "Archive {name}? It stops now: its running turn is cancelled and its engine token is withdrawn. Its workspace, memory and history stay, and you can restore it from the archived list. Conversations that include {name} stay readable."
        );
        self.work.abc.dialog = Some(Dialog::Confirm {
            text,
            action: ConfirmAction::ArchiveAgent { id: id.to_string() },
        });
    }

    fn archived_key(&mut self, key: KeyEvent) {
        let count = self.work.abc.archived_agents.len();
        if let Some(delta) = delta(key.code) {
            self.work.abc.archived_selected = step(self.work.abc.archived_selected, count, delta);
            return;
        }
        match key.code {
            KeyCode::Char('r') => {
                if let Some(agent) = self
                    .work
                    .abc
                    .archived_agents
                    .get(self.work.abc.archived_selected)
                {
                    let id = agent.id.clone();
                    self.abc_send(AbcCommand::SetAgentState {
                        id,
                        state: "active".into(),
                        key: new_key("agent"),
                    });
                }
            }
            KeyCode::Char('v') | KeyCode::Esc => self.work.abc.show_archived = false,
            _ => {}
        }
    }

    pub(super) fn agent_items(&self) -> Vec<PickItem> {
        self.work
            .abc
            .agents
            .iter()
            .map(|agent| PickItem {
                id: agent.id.clone(),
                label: agent.label().to_string(),
                detail: agent.job_description.clone(),
            })
            .collect()
    }

    fn open_template_pick(&mut self) {
        let pick = Pick::new(
            PickPurpose::Template,
            "Add an agent from a template",
            Vec::new(),
        );
        self.work.abc.dialog = Some(Dialog::Pick(pick));
        self.abc_send(AbcCommand::RefreshTemplates);
    }

    pub fn key_conversations(&mut self, key: KeyEvent) {
        if self.abc_dialog_key(key) {
            return;
        }
        if self.work.abc.filtering {
            match key.code {
                KeyCode::Esc => {
                    self.work.abc.filtering = false;
                    self.work.abc.filter.clear();
                }
                KeyCode::Enter => self.work.abc.filtering = false,
                KeyCode::Backspace => {
                    self.work.abc.filter.pop();
                }
                KeyCode::Char(ch) => self.work.abc.filter.push(ch),
                _ => {}
            }
            self.work.abc.list_selected = 0;
            return;
        }
        let count = self.work.abc.visible_conversations().len();
        if let Some(delta) = delta(key.code) {
            self.work.abc.list_selected = step(self.work.abc.list_selected, count, delta);
            return;
        }
        self.conversations_action(key.code);
    }

    fn conversations_action(&mut self, code: KeyCode) {
        match code {
            KeyCode::Enter => {
                let id = self
                    .work
                    .abc
                    .visible_conversations()
                    .get(self.work.abc.list_selected)
                    .map(|conversation| conversation.id.clone());
                if let Some(id) = id {
                    self.open_conversation(&id, Screen::Conversations);
                }
            }
            KeyCode::Char('n') => {
                let pick = Pick::new(
                    PickPurpose::Direct,
                    "New direct conversation",
                    self.agent_items(),
                );
                self.work.abc.dialog = Some(Dialog::Pick(pick));
            }
            KeyCode::Char('g') => {
                let pick = Pick::new(
                    PickPurpose::Group,
                    "New group conversation",
                    self.agent_items(),
                );
                self.work.abc.dialog = Some(Dialog::Pick(pick));
            }
            KeyCode::Char('f') => {
                self.work.abc.kind = self.work.abc.kind.next();
                self.refresh_conversations();
            }
            KeyCode::Char('a') => {
                self.work.abc.list_archived = !self.work.abc.list_archived;
                self.refresh_conversations();
            }
            KeyCode::Char('/') => self.work.abc.filtering = true,
            KeyCode::Char('i') => self.confirm_import(),
            KeyCode::Esc => {
                self.screen = self.work.abc.list_back.take().unwrap_or(Screen::Chat);
            }
            _ => {}
        }
    }

    fn confirm_import(&mut self) {
        let chats = self.importable_chats();
        if chats.is_empty() {
            self.set_notice("this terminal has no older chats to bring in");
            return;
        }
        let text = format!(
            "Bring in {} chats from this terminal as direct conversations? Each keeps its runs as your message and the agent's reply. Doing it again changes nothing.",
            chats.len()
        );
        self.work.abc.dialog = Some(Dialog::Confirm {
            text,
            action: ConfirmAction::Import { chats },
        });
    }

    pub fn key_packages(&mut self, key: KeyEvent) {
        if self.abc_dialog_key(key) {
            return;
        }
        let count = self.work.abc.packages.len();
        if let Some(delta) = delta(key.code) {
            self.work.abc.package_selected = step(self.work.abc.package_selected, count, delta);
            return;
        }
        let selected = self
            .work
            .abc
            .packages
            .get(self.work.abc.package_selected)
            .cloned();
        match (key.code, selected) {
            (KeyCode::Char('i'), _) => {
                let form = Form::new(
                    FormPurpose::InstallPath,
                    "Install a bot package",
                    &[("FILE", "")],
                );
                self.work.abc.dialog = Some(Dialog::Form(form));
            }
            (KeyCode::Char('u'), Some(package)) => match &package.update_available {
                Some(version) => {
                    let text = format!(
                        "Accept {} {version}? Its agents take the new spec and keep their workspace, memory, triggers and model.",
                        package.name
                    );
                    let action = ConfirmAction::AcceptUpdate {
                        id: package.package_id.clone(),
                    };
                    self.work.abc.dialog = Some(Dialog::Confirm { text, action });
                }
                None => self.set_notice(format!("{} has no update waiting", package.name)),
            },
            (KeyCode::Char('x'), Some(package)) => {
                let text = format!(
                    "Remove {}? Its agents are archived and stopped and its entry conversation is archived. Nothing is deleted.",
                    package.name
                );
                let action = ConfirmAction::RemovePackage {
                    id: package.package_id.clone(),
                };
                self.work.abc.dialog = Some(Dialog::Confirm { text, action });
            }
            (KeyCode::Char('e'), _) => {
                let pick = Pick::new(
                    PickPurpose::ExportAgents,
                    "Choose the agents to export",
                    self.agent_items(),
                );
                self.work.abc.dialog = Some(Dialog::Pick(pick));
            }
            (KeyCode::Esc, _) => self.open_assistants(None),
            _ => {}
        }
    }
}

pub(super) fn group_body(pick: &Pick) -> Result<serde_json::Value, String> {
    if pick.chosen.len() < 2 {
        return Err("choose at least two agents with space; the first one leads".to_string());
    }
    let mut body = json!({
        "kind": "group",
        "lead_agent_id": pick.chosen[0],
        "member_ids": pick.chosen[1..],
        "mention_rule": if pick.mentions_only { "mentions_only" } else { "lead" },
    });
    if !pick.group_title.trim().is_empty() {
        body["title"] = json!(pick.group_title.trim());
    }
    Ok(body)
}
