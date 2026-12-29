//! Durable coding session metadata and its small app-data index.
//!
//! The transcript store is the source of truth for run status, counts and
//! cost. This module keeps only discovery metadata (engine session binding,
//! workspace, model/mode selection, title) in `coding/sessions.json` and
//! mirrors each change into the store as a session-scoped unmapped record.

use crate::json::Json;

pub const SOURCE: &str = "hutch:coding";

mod index;
pub use index::SessionIndex;

#[derive(Clone, Debug)]
pub struct SessionRecord {
    pub session_id: String,
    pub engine: String,
    pub workspace_id: String,
    pub workspace: String,
    pub branch: Option<String>,
    pub worktree_branch: Option<String>,
    pub engine_session_id: String,
    pub auth_mode: String,
    pub model_source: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub mode: Option<String>,
    pub effort: Option<String>,
    pub trusted: bool,
    pub warning: Option<String>,
    pub capabilities: Json,
    pub options: Json,
    pub created_at: String,
    pub updated_at: String,
    pub last_run_id: Option<String>,
    pub first_run_id: Option<String>,
    pub title: Option<String>,
}

impl SessionRecord {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("session_id", Json::string(&self.session_id)),
            ("engine", Json::string(&self.engine)),
            ("workspace_id", Json::string(&self.workspace_id)),
            ("workspace", Json::string(&self.workspace)),
            ("branch", Json::from(self.branch.clone())),
            ("worktree_branch", Json::from(self.worktree_branch.clone())),
            ("engine_session_id", Json::string(&self.engine_session_id)),
            ("auth_mode", Json::string(&self.auth_mode)),
            ("model_source", Json::string(&self.model_source)),
            ("provider", Json::from(self.provider.clone())),
            ("model", Json::from(self.model.clone())),
            ("mode", Json::from(self.mode.clone())),
            ("effort", Json::from(self.effort.clone())),
            ("trusted", Json::from(self.trusted)),
            ("warning", Json::from(self.warning.clone())),
            ("capabilities", self.capabilities.clone()),
            ("options", self.options.clone()),
            ("created_at", Json::string(&self.created_at)),
            ("updated_at", Json::string(&self.updated_at)),
            ("last_run_id", Json::from(self.last_run_id.clone())),
            ("first_run_id", Json::from(self.first_run_id.clone())),
            ("title", Json::from(self.title.clone())),
        ])
    }

    pub fn from_json(value: &Json) -> Option<Self> {
        Some(Self {
            session_id: text(value, "session_id")?,
            engine: text(value, "engine")?,
            workspace_id: text(value, "workspace_id")?,
            workspace: text(value, "workspace")?,
            branch: optional(value, "branch"),
            worktree_branch: optional(value, "worktree_branch"),
            engine_session_id: text(value, "engine_session_id")?,
            auth_mode: text(value, "auth_mode").unwrap_or_else(|| "proxy".to_string()),
            model_source: text(value, "model_source")
                .unwrap_or_else(|| "engine_native".to_string()),
            provider: optional(value, "provider"),
            model: optional(value, "model"),
            mode: optional(value, "mode"),
            effort: optional(value, "effort"),
            trusted: value
                .get("trusted")
                .and_then(Json::as_bool)
                .unwrap_or(false),
            warning: optional(value, "warning"),
            capabilities: value.get("capabilities").cloned().unwrap_or(Json::Null),
            options: value.get("options").cloned().unwrap_or(Json::Null),
            created_at: text(value, "created_at").unwrap_or_default(),
            updated_at: text(value, "updated_at").unwrap_or_default(),
            last_run_id: optional(value, "last_run_id"),
            first_run_id: optional(value, "first_run_id"),
            title: optional(value, "title"),
        })
    }
}

fn text(value: &Json, key: &str) -> Option<String> {
    value.get(key).and_then(Json::as_str).map(str::to_string)
}

fn optional(value: &Json, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Json::as_str)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
}
