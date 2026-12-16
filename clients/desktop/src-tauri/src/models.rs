use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Assistant {
    pub id: String,
    pub name: String,
    pub resident: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub fallback: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Message {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub time: String,
    #[serde(default)]
    pub assistant_id: String,
    #[serde(default)]
    pub job_chat_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatSummary {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub assistant_id: String,
    pub assistant_name: String,
    pub resident: String,
    pub state: String,
    pub group: String,
    pub updated: String,
    pub summary: String,
    pub detail: String,
    pub cost: String,
    pub elapsed: String,
    pub href: String,
    #[serde(default)]
    pub origin_channel: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatView {
    pub summary: ChatSummary,
    pub messages: Vec<Message>,
    pub assistant: Assistant,
    pub opened_from: String,
    pub needs_you: Value,
    pub status_line: String,
    #[serde(default)]
    pub task: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct SendResult {
    pub chat_id: String,
    pub created: Option<ChatSummary>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FileVersion {
    pub label: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub current: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FileExport {
    pub label: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct FileSource {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub seq: Option<u64>,
    #[serde(default)]
    pub href: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FileItem {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub size: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub made_by: String,
    #[serde(default)]
    pub made_by_name: String,
    #[serde(default)]
    pub from_chat_id: String,
    #[serde(default)]
    pub from_chat_title: String,
    #[serde(default)]
    pub when: String,
    #[serde(default)]
    pub filter: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub body: Vec<String>,
    #[serde(default)]
    pub columns: Vec<String>,
    #[serde(default)]
    pub rows: Vec<Vec<String>>,
    #[serde(default)]
    pub sources: String,
    #[serde(default)]
    pub versions: Vec<FileVersion>,
    #[serde(default)]
    pub exports: Vec<FileExport>,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub source_items: Vec<FileSource>,
    #[serde(default)]
    pub run_id: String,
    #[serde(default)]
    pub chat_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileView {
    pub file: FileItem,
    pub href: String,
    pub from_chat_href: String,
    #[serde(default)]
    pub run_href: String,
}
