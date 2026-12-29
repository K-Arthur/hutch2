//! Capability negotiation for ACP engines.
//!
//! OpenCode and Command Code agree on protocol 1 but differ in how modes are
//! exposed and what session operations they list. Nothing in the workspace
//! assumes identical features: adapters read these parsed capabilities and
//! refuse a requested model, mode or effort the engine did not advertise.

use crate::json::Json;

pub use super::caps_options::{ModeSurface, SessionOptions};

const MAX_TEXT: usize = 400;

#[derive(Clone, Debug)]
pub struct AuthMethod {
    pub id: String,
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug)]
pub struct AgentCapabilities {
    pub protocol_version: u32,
    pub agent_name: String,
    pub agent_version: String,
    pub load_session: bool,
    pub session_caps: Vec<String>,
    pub prompt_image: bool,
    pub prompt_embedded_context: bool,
    pub prompt_audio: bool,
    pub mcp_http: bool,
    pub mcp_sse: bool,
    pub steering: bool,
    pub auth_methods: Vec<AuthMethod>,
}

impl AgentCapabilities {
    pub fn parse(result: &Json) -> Self {
        let caps = result.get("agentCapabilities").unwrap_or(result);
        let info = result.get("agentInfo");
        Self {
            protocol_version: result
                .get("protocolVersion")
                .and_then(Json::as_u32)
                .unwrap_or(0),
            agent_name: text_field(info, "name").unwrap_or_else(|| "Unknown engine".to_string()),
            agent_version: text_field(info, "version").unwrap_or_default(),
            load_session: bool_field(caps, "loadSession"),
            session_caps: session_caps(caps),
            prompt_image: nested_bool(caps, "promptCapabilities", "image"),
            prompt_embedded_context: nested_bool(caps, "promptCapabilities", "embeddedContext"),
            prompt_audio: nested_bool(caps, "promptCapabilities", "audio"),
            mcp_http: nested_bool(caps, "mcpCapabilities", "http"),
            mcp_sse: nested_bool(caps, "mcpCapabilities", "sse"),
            steering: result
                .get("_meta")
                .and_then(|meta| meta.get("steering"))
                .and_then(|steering| steering.get("supported"))
                .and_then(Json::as_bool)
                .unwrap_or(false),
            auth_methods: auth_methods(result.get("authMethods")),
        }
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("protocol_version", Json::from(self.protocol_version)),
            ("agent_name", Json::string(&self.agent_name)),
            ("agent_version", Json::string(&self.agent_version)),
            ("load_session", Json::from(self.load_session)),
            (
                "session_capabilities",
                Json::Array(self.session_caps.iter().map(Json::string).collect()),
            ),
            (
                "prompt",
                Json::object(vec![
                    ("image", Json::from(self.prompt_image)),
                    ("embedded_context", Json::from(self.prompt_embedded_context)),
                    ("audio", Json::from(self.prompt_audio)),
                ]),
            ),
            (
                "mcp",
                Json::object(vec![
                    ("http", Json::from(self.mcp_http)),
                    ("sse", Json::from(self.mcp_sse)),
                ]),
            ),
            ("steering", Json::from(self.steering)),
            (
                "auth_methods",
                Json::Array(
                    self.auth_methods
                        .iter()
                        .map(|method| {
                            Json::object(vec![
                                ("id", Json::string(&method.id)),
                                ("name", Json::string(&method.name)),
                                ("description", Json::string(&method.description)),
                            ])
                        })
                        .collect(),
                ),
            ),
        ])
    }
}
fn session_caps(caps: &Json) -> Vec<String> {
    let Some(entries) = caps.get("sessionCapabilities").and_then(Json::as_object) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries.iter().map(|(name, _)| name.clone()).collect();
    names.sort();
    names
}

fn auth_methods(value: Option<&Json>) -> Vec<AuthMethod> {
    value
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(AuthMethod {
                        id: text_field(Some(item), "id")?,
                        name: clipped(text_field(Some(item), "name")),
                        description: clipped(text_field(Some(item), "description")),
                    })
                })
                .take(16)
                .collect()
        })
        .unwrap_or_default()
}

fn bool_field(value: &Json, key: &str) -> bool {
    value.get(key).and_then(Json::as_bool).unwrap_or(false)
}

fn nested_bool(value: &Json, outer: &str, inner: &str) -> bool {
    value
        .get(outer)
        .map(|object| bool_field(object, inner))
        .unwrap_or(false)
}

pub(super) fn text_field(value: Option<&Json>, key: &str) -> Option<String> {
    value
        .and_then(|item| item.get(key))
        .and_then(Json::as_str)
        .map(str::to_string)
}

pub(super) fn clipped(value: Option<String>) -> String {
    match value {
        Some(text) if text.chars().count() > MAX_TEXT => {
            text.chars().take(MAX_TEXT - 1).collect::<String>() + "…"
        }
        Some(text) => text,
        None => String::new(),
    }
}
