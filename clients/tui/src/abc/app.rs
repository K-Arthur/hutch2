//! Opening and leaving the agents, conversations and bot-package screens,
//! and the actions their keys take. Each action sends one command to the
//! worker; the answer arrives as an [`AbcEvent`] (see `abc_events.rs`).
use serde_json::{Value, json};

use super::model::AgentRow;
use super::{AbcCommand, OpenConversation, new_key};
use crate::app::{App, Overlay, Screen};
use crate::events::WorkerCommand;

impl App {
    pub fn abc_send(&mut self, command: AbcCommand) {
        match &self.worker_tx {
            Some(tx) if tx.send(WorkerCommand::Abc(command)).is_ok() => {}
            _ => self.set_notice("not connected to the daemon; nothing was sent"),
        }
    }

    pub fn refresh_agents(&mut self) {
        self.abc_send(AbcCommand::RefreshAgents { archived: false });
        if self.work.abc.show_archived {
            self.abc_send(AbcCommand::RefreshAgents { archived: true });
        }
    }

    pub fn open_conversations(&mut self) {
        if !matches!(self.screen, Screen::Conversations | Screen::Conversation) {
            self.work.abc.list_back = Some(self.screen);
        }
        self.leave_open_conversation();
        self.screen = Screen::Conversations;
        self.overlay = Overlay::None;
        self.notice = None;
        self.work.abc.dialog = None;
        self.refresh_conversations();
        self.abc_send(AbcCommand::RefreshAgents { archived: false });
        self.dirty = true;
    }

    pub fn refresh_conversations(&mut self) {
        self.work.abc.conversations_loading = true;
        let query = self.work.abc.list_query();
        self.abc_send(AbcCommand::RefreshConversations { query });
    }

    pub fn open_conversation(&mut self, id: &str, back: Screen) {
        self.leave_open_conversation();
        self.work.abc.conversation_back = Some(back);
        self.work.abc.opening = Some(id.to_string());
        self.screen = Screen::Conversation;
        self.overlay = Overlay::None;
        self.work.abc.dialog = None;
        self.abc_send(AbcCommand::Open { id: id.to_string() });
        self.dirty = true;
    }

    /// A direct conversation with one agent: the newest one, or a new one.
    pub fn open_direct_with(&mut self, agent_id: &str) {
        let back = self.screen;
        self.leave_open_conversation();
        self.work.abc.conversation_back = Some(back);
        self.work.abc.opening = Some(format!("direct:{agent_id}"));
        self.screen = Screen::Conversation;
        self.abc_send(AbcCommand::OpenDirect {
            agent_id: agent_id.to_string(),
            key: new_key("dm"),
        });
    }

    pub fn leave_open_conversation(&mut self) {
        if self.work.abc.open.take().is_some() || self.work.abc.opening.take().is_some() {
            self.abc_send(AbcCommand::Unwatch);
        }
    }

    pub fn close_conversation(&mut self) {
        self.leave_open_conversation();
        match self
            .work
            .abc
            .conversation_back
            .unwrap_or(Screen::Conversations)
        {
            Screen::Conversations => self.open_conversations(),
            Screen::Assistants => self.open_assistants(None),
            other => {
                self.screen = other;
                self.dirty = true;
            }
        }
    }

    pub fn open_packages(&mut self) {
        self.screen = Screen::BotPackages;
        self.overlay = Overlay::None;
        self.work.abc.dialog = None;
        self.abc_send(AbcCommand::RefreshPackages);
        self.abc_send(AbcCommand::RefreshAgents { archived: false });
        self.dirty = true;
    }

    /// The agents of the open conversation, with names when the roster knows them.
    pub fn open_members(&self) -> Vec<AgentRow> {
        let Some(open) = &self.work.abc.open else {
            return Vec::new();
        };
        open.conversation
            .agent_ids()
            .into_iter()
            .map(|id| {
                self.work.abc.agent(&id).cloned().unwrap_or(AgentRow {
                    name: id.clone(),
                    id,
                    ..AgentRow::default()
                })
            })
            .collect()
    }

    pub fn open_conversation_id(&self) -> Option<String> {
        self.work
            .abc
            .open
            .as_ref()
            .map(|open| open.conversation.id.clone())
    }

    pub fn patch_open(&mut self, patch: Value) {
        if let Some(id) = self.open_conversation_id() {
            self.abc_send(AbcCommand::Patch {
                id,
                patch,
                key: new_key("conv"),
            });
        }
    }

    pub fn stop_open_turns(&mut self) {
        let Some(open) = &self.work.abc.open else {
            return;
        };
        if !open.running() {
            self.set_notice("nothing is running in this conversation");
            return;
        }
        let id = open.conversation.id.clone();
        self.abc_send(AbcCommand::Cancel {
            id,
            key: new_key("cancel"),
        });
    }

    /// Sends the composer's text as a message, keeping it until the daemon takes it.
    pub fn post_open(&mut self, text: String) {
        let Some(open) = self.work.abc.open.as_mut() else {
            return;
        };
        if open.sending {
            self.set_notice("the last message is still being sent");
            return;
        }
        open.sending = true;
        open.error = None;
        let id = open.conversation.id.clone();
        self.abc_send(AbcCommand::Post {
            id,
            text,
            key: new_key("msg"),
        });
    }

    pub fn handoff_open(&mut self, agent_id: String, task: String) {
        let Some(open) = &self.work.abc.open else {
            return;
        };
        let item_ids: Vec<String> = open
            .messages
            .iter()
            .filter(|message| open.marked.contains(&message.id))
            .map(|message| message.id.clone())
            .collect();
        let body = json!({ "agent_id": agent_id, "task": task, "item_ids": item_ids });
        let id = open.conversation.id.clone();
        self.abc_send(AbcCommand::Handoff {
            id,
            body,
            key: new_key("handoff"),
        });
    }

    /// The terminal's old run-derived chats, as the import route reads them.
    pub fn importable_chats(&self) -> Vec<Value> {
        self.public_chats()
            .into_iter()
            .filter(|chat| !chat.run_ids.is_empty())
            .map(|chat| {
                json!({
                    "id": chat.id,
                    "title": chat.title,
                    "agent_id": chat.bot_id,
                    "run_ids": chat.run_ids,
                })
            })
            .collect()
    }

    pub fn set_open(&mut self, open: OpenConversation) {
        let after = open.seq;
        let id = open.conversation.id.clone();
        self.work.abc.open = Some(open);
        self.work.abc.opening = None;
        self.abc_send(AbcCommand::Watch { id, after });
    }
}
