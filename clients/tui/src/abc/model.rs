//! The shapes the daemon returns for agents, conversations and bot packages
//! (C1 1.11.0). Every field defaults, so an older daemon's missing field
//! reads as empty rather than failing the whole list.
use serde::Deserialize;
use serde_json::Value;

use crate::model::BotModel;

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Origin {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct AgentRow {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub face: String,
    #[serde(default)]
    pub job_description: String,
    /// `null` for the main agent before it has a config file.
    #[serde(default)]
    pub persona: Option<String>,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub origin: Origin,
    #[serde(default)]
    pub delegates: Vec<String>,
    #[serde(default)]
    pub model: Option<BotModel>,
    #[serde(default)]
    pub tools: Option<Vec<String>>,
}

impl AgentRow {
    pub fn label(&self) -> &str {
        if self.name.trim().is_empty() {
            &self.id
        } else {
            &self.name
        }
    }

    pub fn archived(&self) -> bool {
        self.state == "archived"
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Template {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub face: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub version: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Participant {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub role: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Author {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub id: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Message {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub conv_seq: u64,
    #[serde(default)]
    pub author: Author,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub mentions: Vec<String>,
    #[serde(default)]
    pub in_reply_to: Option<String>,
    #[serde(default)]
    pub run_id: Option<String>,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct OpenTurn {
    #[serde(default)]
    pub turn_id: String,
    #[serde(default)]
    pub agent_id: String,
    #[serde(default)]
    pub message_id: String,
    #[serde(default)]
    pub run_id: Option<String>,
    #[serde(default)]
    pub state: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Conversation {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub lead_agent_id: Option<String>,
    #[serde(default)]
    pub mention_rule: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub participants: Vec<Participant>,
    #[serde(default)]
    pub message_count: u64,
    #[serde(default)]
    pub last_message: Option<Message>,
    #[serde(default)]
    pub open_turns: Vec<OpenTurn>,
    #[serde(default)]
    pub conv_seq: u64,
}

impl Conversation {
    pub fn agent_ids(&self) -> Vec<String> {
        self.participants
            .iter()
            .filter(|participant| participant.kind == "agent")
            .map(|participant| participant.id.clone())
            .collect()
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct ConversationPage {
    #[serde(default)]
    pub items: Vec<Conversation>,
    #[serde(default)]
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct MessagePage {
    #[serde(default)]
    pub items: Vec<Message>,
    #[serde(default)]
    pub next_after: Option<u64>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct HandoffItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub content: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct HandoffNote {
    #[serde(default)]
    pub from_chat: String,
    #[serde(default)]
    pub to_bot: String,
    #[serde(default)]
    pub task: String,
    #[serde(default)]
    pub items: Vec<HandoffItem>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct HandedOff {
    #[serde(default)]
    pub conversation: Conversation,
    #[serde(default)]
    pub handoff: HandoffNote,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Package {
    #[serde(default)]
    pub package_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub publisher_key: String,
    #[serde(default)]
    pub agent_ids: Vec<String>,
    #[serde(default)]
    pub conversation_id: Option<String>,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub update_available: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct PackageList {
    #[serde(default)]
    pub packages: Vec<Package>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Publisher {
    #[serde(default)]
    pub fingerprint: String,
    #[serde(default)]
    pub yours: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Review {
    #[serde(default)]
    pub package_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub digest: String,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub publisher: Publisher,
    #[serde(default)]
    pub agents: Vec<Value>,
    #[serde(default)]
    pub permission_words: Vec<String>,
    #[serde(default)]
    pub missing_skills: Vec<String>,
    #[serde(default)]
    pub conflicts: Vec<String>,
}

impl Review {
    /// Install and update are the only actions a review can be accepted for.
    pub fn acceptable(&self) -> bool {
        matches!(self.action.as_str(), "install" | "update")
    }
}
