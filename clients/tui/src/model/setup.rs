use serde::Deserialize;

use super::BotView;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct SetupProvider {
    #[serde(default)]
    pub connected: bool,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub local: bool,
    #[serde(default)]
    pub key_ref: Option<String>,
    #[serde(default)]
    pub key_present: Option<bool>,
    #[serde(default)]
    pub connected_at: Option<u64>,
    #[serde(default)]
    pub test_run_id: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct SetupWorkspace {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub exists: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct SetupView {
    #[serde(default)]
    pub setup_complete: bool,
    #[serde(default)]
    pub provider: SetupProvider,
    #[serde(default)]
    pub workspace: SetupWorkspace,
    #[serde(default)]
    pub default_workspace: SetupWorkspace,
    #[serde(default)]
    pub bot: Option<BotView>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct LocalModel {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub context_length: Option<u32>,
    #[serde(default)]
    pub state: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ConnectResult {
    #[serde(default)]
    pub connected: bool,
    #[serde(default)]
    pub running: bool,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub local: bool,
    #[serde(default)]
    pub models: Vec<LocalModel>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct WorkspaceResult {
    #[serde(default)]
    pub workspace: String,
    #[serde(default)]
    pub bot_workspace_updated: bool,
}
