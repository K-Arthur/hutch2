//! Workspace registry record serialization.

use crate::json::Json;

#[derive(Clone, Debug)]
pub struct WorkspaceRecord {
    pub id: String,
    pub name: String,
    pub path: String,
    pub trusted: bool,
    pub created_at: String,
    pub updated_at: String,
    pub worktree_of: Option<String>,
    pub branch: Option<String>,
}

impl WorkspaceRecord {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("id", Json::string(&self.id)),
            ("name", Json::string(&self.name)),
            ("path", Json::string(&self.path)),
            ("trusted", Json::from(self.trusted)),
            ("created_at", Json::string(&self.created_at)),
            ("updated_at", Json::string(&self.updated_at)),
            ("worktree_of", Json::from(self.worktree_of.clone())),
            ("branch", Json::from(self.branch.clone())),
        ])
    }

    pub fn from_json(value: &Json) -> Option<Self> {
        Some(Self {
            id: text(value, "id")?,
            name: text(value, "name")?,
            path: text(value, "path")?,
            trusted: value
                .get("trusted")
                .and_then(Json::as_bool)
                .unwrap_or(false),
            created_at: text(value, "created_at").unwrap_or_default(),
            updated_at: text(value, "updated_at").unwrap_or_default(),
            worktree_of: optional(value, "worktree_of"),
            branch: optional(value, "branch"),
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
