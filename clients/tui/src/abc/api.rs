//! Calls to the agents, conversations and bot-package routes. Each write
//! carries the caller's idempotency key, so a retry after a dropped
//! connection replays the first answer instead of doing the work twice.
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::model::{
    AgentRow, Conversation, ConversationPage, HandedOff, Message, MessagePage, PackageList, Review,
    Template,
};
use crate::channel::DaemonClient;
use crate::model::Problem;

const READ: Duration = Duration::from_secs(5);
const WRITE: Duration = Duration::from_secs(20);
/// The most messages one conversation loads when it opens.
pub const MESSAGE_LIMIT: usize = 1000;
/// The daemon refuses a package file above this size; the client checks
/// first so a huge file is never read into memory.
pub const PACKAGE_LIMIT: u64 = 256 * 1024;

fn decode<T: DeserializeOwned>(value: Value) -> Result<T, Problem> {
    serde_json::from_value(value)
        .map_err(|error| Problem::new(0, "bad_response", format!("unexpected reply: {error}")))
}

pub fn encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn agents(client: &DaemonClient, archived: bool) -> Result<Vec<AgentRow>, Problem> {
    let state = if archived { "archived" } else { "active" };
    decode(client.get(&format!("/v1/agents?state={state}"), READ)?)
}

pub fn templates(client: &DaemonClient) -> Result<Vec<Template>, Problem> {
    decode(client.get("/v1/agent-templates", READ)?)
}

pub fn create_agent(client: &DaemonClient, body: &Value, key: &str) -> Result<AgentRow, Problem> {
    decode(client.post_keyed("/v1/agents", Some(body), WRITE, key)?)
}

pub fn clone_agent(
    client: &DaemonClient,
    source: &str,
    body: &Value,
    key: &str,
) -> Result<AgentRow, Problem> {
    let path = format!("/v1/agents/{}/clone", encode(source));
    decode(client.post_keyed(&path, Some(body), WRITE, key)?)
}

pub fn set_agent_state(
    client: &DaemonClient,
    id: &str,
    state: &str,
    key: &str,
) -> Result<AgentRow, Problem> {
    let path = format!("/v1/agents/{}", encode(id));
    let body = json!({ "state": state });
    decode(client.patch_keyed(&path, Some(&body), WRITE, key)?)
}

pub fn agent(client: &DaemonClient, id: &str) -> Result<AgentRow, Problem> {
    decode(client.get(&format!("/v1/agents/{}", encode(id)), READ)?)
}

/// Saves an agent's edited fields; the body holds only what changed.
pub fn patch_agent(
    client: &DaemonClient,
    id: &str,
    body: &Value,
    key: &str,
) -> Result<AgentRow, Problem> {
    let path = format!("/v1/agents/{}", encode(id));
    decode(client.patch_keyed(&path, Some(body), WRITE, key)?)
}

pub fn conversations(client: &DaemonClient, query: &str) -> Result<ConversationPage, Problem> {
    decode(client.get(&format!("/v1/conversations?{query}"), READ)?)
}

pub fn conversation(client: &DaemonClient, id: &str) -> Result<Conversation, Problem> {
    decode(client.get(&format!("/v1/conversations/{}", encode(id)), READ)?)
}

/// Every message up to [`MESSAGE_LIMIT`], oldest first, a page at a time.
pub fn messages(client: &DaemonClient, id: &str) -> Result<Vec<Message>, Problem> {
    let mut all = Vec::new();
    let mut after = 0u64;
    while all.len() < MESSAGE_LIMIT {
        let path = format!(
            "/v1/conversations/{}/messages?after={after}&limit=200",
            encode(id)
        );
        let page: MessagePage = decode(client.get(&path, READ)?)?;
        all.extend(page.items);
        match page.next_after {
            Some(next) if next > after => after = next,
            _ => break,
        }
    }
    all.truncate(MESSAGE_LIMIT);
    Ok(all)
}

pub fn create_conversation(
    client: &DaemonClient,
    body: &Value,
    key: &str,
) -> Result<Conversation, Problem> {
    decode(client.post_keyed("/v1/conversations", Some(body), WRITE, key)?)
}

fn conversation_path(id: &str, tail: &str) -> String {
    format!("/v1/conversations/{}{tail}", encode(id))
}

pub fn post_message(
    client: &DaemonClient,
    id: &str,
    text: &str,
    key: &str,
) -> Result<Value, Problem> {
    let body = json!({ "text": text });
    client.post_keyed(&conversation_path(id, "/messages"), Some(&body), WRITE, key)
}

pub fn cancel(client: &DaemonClient, id: &str, key: &str) -> Result<Value, Problem> {
    client.post_keyed(
        &conversation_path(id, "/cancel"),
        Some(&json!({})),
        WRITE,
        key,
    )
}

pub fn patch_conversation(
    client: &DaemonClient,
    id: &str,
    patch: &Value,
    key: &str,
) -> Result<Conversation, Problem> {
    decode(client.patch_keyed(&conversation_path(id, ""), Some(patch), WRITE, key)?)
}

pub fn add_participant(
    client: &DaemonClient,
    id: &str,
    agent_id: &str,
    key: &str,
) -> Result<Conversation, Problem> {
    let body = json!({ "agent_id": agent_id });
    let path = conversation_path(id, "/participants");
    decode(client.post_keyed(&path, Some(&body), WRITE, key)?)
}

pub fn remove_participant(
    client: &DaemonClient,
    id: &str,
    agent_id: &str,
    key: &str,
) -> Result<Conversation, Problem> {
    let path = conversation_path(id, &format!("/participants/{}", encode(agent_id)));
    decode(client.request_with_key("DELETE", &path, None, WRITE, Some(key))?)
}

pub fn handoff(
    client: &DaemonClient,
    id: &str,
    body: &Value,
    key: &str,
) -> Result<HandedOff, Problem> {
    decode(client.post_keyed(&conversation_path(id, "/handoff"), Some(body), WRITE, key)?)
}

pub fn import(client: &DaemonClient, chats: &[Value], key: &str) -> Result<Value, Problem> {
    let body = json!({ "source": "tui", "chats": chats });
    client.post_keyed("/v1/conversations/import", Some(&body), WRITE, key)
}

pub fn packages(client: &DaemonClient) -> Result<PackageList, Problem> {
    decode(client.get("/v1/bot-packages", READ)?)
}

pub fn review(client: &DaemonClient, package: &Value) -> Result<Review, Problem> {
    let body = json!({ "package": package });
    decode(client.post("/v1/bot-packages/review", Some(&body), WRITE)?)
}

pub fn install(
    client: &DaemonClient,
    package: &Value,
    digest: &str,
    key: &str,
) -> Result<Value, Problem> {
    let body = json!({ "package": package, "digest": digest });
    client.post_keyed("/v1/bot-packages", Some(&body), WRITE, key)
}

pub fn accept_update(client: &DaemonClient, id: &str, key: &str) -> Result<Value, Problem> {
    let path = format!("/v1/bot-packages/{}/update", encode(id));
    client.post_keyed(&path, Some(&json!({})), WRITE, key)
}

pub fn remove_package(client: &DaemonClient, id: &str, key: &str) -> Result<Value, Problem> {
    let path = format!("/v1/bot-packages/{}", encode(id));
    client.request_with_key("DELETE", &path, None, WRITE, Some(key))
}

pub fn export(client: &DaemonClient, body: &Value, key: &str) -> Result<Value, Problem> {
    client.post_keyed("/v1/bot-packages/export", Some(body), WRITE, key)
}
