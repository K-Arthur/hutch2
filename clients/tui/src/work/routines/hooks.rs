//! Webhook triggers as `GET /v1/hooks` lists them: which ones have a token
//! of their own. The token itself is never in this list.

use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct HookView {
    pub bot_id: String,
    pub path: String,
    #[serde(default)]
    pub inbound_path: String,
    #[serde(default)]
    pub token_set: bool,
}

/// The daemon keys a trigger by its path with a leading slash.
pub fn normalize(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    }
}

pub fn find<'a>(hooks: &'a [HookView], bot_id: &str, path: &str) -> Option<&'a HookView> {
    let path = normalize(path);
    hooks
        .iter()
        .find(|hook| hook.bot_id == bot_id && normalize(&hook.path) == path)
}
