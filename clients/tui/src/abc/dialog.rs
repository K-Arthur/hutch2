//! The small dialogs the agents, conversations and bot-package screens open
//! over themselves: a form of named text fields, a pick list, a yes-or-no
//! question and a package review. They live with the screens rather than in
//! the global overlay so closing a screen closes its dialog too.
use serde_json::Value;

use super::model::Review;

#[derive(Clone, Debug, PartialEq)]
pub enum FormPurpose {
    /// Duplicate an agent: new id and name.
    Clone { source: String },
    /// Rename the open conversation.
    Rename { id: String },
    /// Read a package file for review.
    InstallPath,
    /// Sign the chosen agents into a package and save it.
    Export { agent_ids: Vec<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    pub purpose: FormPurpose,
    pub title: String,
    pub fields: Vec<(String, String)>,
    pub focused: usize,
    pub error: Option<String>,
}

impl Form {
    pub fn new(purpose: FormPurpose, title: &str, fields: &[(&str, &str)]) -> Self {
        Self {
            purpose,
            title: title.to_string(),
            fields: fields
                .iter()
                .map(|(label, value)| ((*label).to_string(), (*value).to_string()))
                .collect(),
            focused: 0,
            error: None,
        }
    }

    pub fn value(&self, index: usize) -> &str {
        self.fields.get(index).map_or("", |(_, value)| value.trim())
    }

    pub fn type_char(&mut self, ch: char) {
        if let Some((_, value)) = self.fields.get_mut(self.focused) {
            value.push(ch);
        }
        self.error = None;
    }

    pub fn backspace(&mut self) {
        if let Some((_, value)) = self.fields.get_mut(self.focused) {
            value.pop();
        }
    }

    pub fn next_field(&mut self, step: isize) {
        let count = self.fields.len().max(1) as isize;
        self.focused = (self.focused as isize + step).rem_euclid(count) as usize;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickPurpose {
    /// A direct conversation with one agent.
    Direct,
    /// A group: the first agent chosen leads.
    Group,
    /// Add a ready-made template as a new agent.
    Template,
    /// Choose the agents a package export signs.
    ExportAgents,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PickItem {
    pub id: String,
    pub label: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub purpose: PickPurpose,
    pub title: String,
    pub items: Vec<PickItem>,
    pub selected: usize,
    /// Chosen ids in the order they were chosen; one-choice picks leave it empty.
    pub chosen: Vec<String>,
    /// Groups only: an unaddressed message is context and starts no turn.
    pub mentions_only: bool,
    /// Groups only: an optional title, typed after tab.
    pub group_title: String,
    pub typing: bool,
    pub error: Option<String>,
}

impl Pick {
    pub fn new(purpose: PickPurpose, title: &str, items: Vec<PickItem>) -> Self {
        Self {
            purpose,
            title: title.to_string(),
            items,
            selected: 0,
            chosen: Vec::new(),
            mentions_only: false,
            group_title: String::new(),
            typing: false,
            error: None,
        }
    }

    pub fn many(&self) -> bool {
        matches!(self.purpose, PickPurpose::Group | PickPurpose::ExportAgents)
    }

    pub fn move_by(&mut self, step: isize) {
        let count = self.items.len() as isize;
        if count == 0 {
            return;
        }
        self.selected = (self.selected as isize + step).clamp(0, count - 1) as usize;
    }

    pub fn toggle(&mut self) {
        let Some(item) = self.items.get(self.selected) else {
            return;
        };
        if let Some(at) = self.chosen.iter().position(|id| id == &item.id) {
            self.chosen.remove(at);
        } else {
            self.chosen.push(item.id.clone());
        }
        self.error = None;
    }

    pub fn current(&self) -> Option<&PickItem> {
        self.items.get(self.selected)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConfirmAction {
    ArchiveAgent { id: String },
    ArchiveConversation { id: String },
    RemovePackage { id: String },
    AcceptUpdate { id: String },
    Import { chats: Vec<Value> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    Form(Form),
    Pick(Pick),
    Confirm {
        text: String,
        action: ConfirmAction,
    },
    Review {
        review: Box<Review>,
        package: Box<Value>,
    },
}
