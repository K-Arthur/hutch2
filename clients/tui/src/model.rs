use std::collections::BTreeMap;
use std::fmt;

use serde::Deserialize;
use serde_json::Value;

mod setup;
pub use setup::*;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Problem {
    #[serde(default)]
    pub status: u16,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub retryable: bool,
}
impl Problem {
    pub fn new(status: u16, code: &str, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.to_string(),
            message: message.into(),
            retryable: false,
        }
    }
    pub fn with_status(mut self, status: u16) -> Self {
        self.status = status;
        self
    }
    pub fn text(&self) -> String {
        if self.status > 0 {
            format!("{} ({}) - {}", self.code, self.status, self.message)
        } else {
            format!("{}: {}", self.code, self.message)
        }
    }
}
impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.text())
    }
}
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct DaemonFailure {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub log_tail: Vec<String>,
    #[serde(default)]
    pub at: String,
}
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct DaemonStatus {
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub word: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub intended: String,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub failure: Option<DaemonFailure>,
    #[serde(default)]
    pub log_path: String,
    #[serde(default)]
    pub restart_count: u32,
}

impl DaemonStatus {
    pub fn is_running(&self) -> bool {
        self.state == "running"
    }

    pub fn is_stopped(&self) -> bool {
        self.state == "stopped"
    }

    pub fn is_crashed(&self) -> bool {
        self.state == "crashed"
    }

    pub fn needs_start(&self) -> bool {
        self.is_stopped() || self.is_crashed()
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct BotModel {
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default, deserialize_with = "bool_or_null")]
    pub zdr: bool,
    #[serde(default, deserialize_with = "bool_or_null")]
    pub persistent: bool,
}

fn bool_or_null<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<bool>::deserialize(deserializer)?.unwrap_or(false))
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct BotMemory {
    #[serde(default)]
    pub shared_with: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct BotSchedule {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub expression: Option<String>,
    #[serde(default)]
    pub timezone: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct BotTrigger {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub subject_contains: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct BotView {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub configured: bool,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub paused_since: Option<String>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub face: String,
    #[serde(default)]
    pub job_description: String,
    #[serde(default)]
    pub tools: Option<Vec<String>>,
    #[serde(default)]
    pub workspace: Option<String>,
    #[serde(default)]
    pub memory: Option<BotMemory>,
    #[serde(default)]
    pub model: Option<BotModel>,
    #[serde(default)]
    pub schedule: Option<BotSchedule>,
    #[serde(default)]
    pub triggers: Option<Vec<BotTrigger>>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct ProviderRecord {
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub bot_id: String,
    #[serde(default)]
    pub key_ref: String,
    #[serde(default)]
    pub limit_enforced_by: String,
    #[serde(default)]
    pub provider_spend_limit_usd: Option<f64>,
    #[serde(default)]
    pub hutch_cap_usd: Option<f64>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct ProviderZdr {
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub enforcement: String,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub excludes: Vec<String>,
    #[serde(default)]
    pub note: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct ProviderKeys {
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub records: Vec<ProviderRecord>,
    #[serde(default)]
    pub zdr: Vec<ProviderZdr>,
    #[serde(default)]
    pub catalog: serde_json::Value,
}
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Caps {
    #[serde(default)]
    pub per_run_usd: Option<f64>,
    #[serde(default)]
    pub per_day_usd: Option<f64>,
    #[serde(default)]
    pub per_action_class_usd: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct CapsView {
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub unavailable_reason: Option<String>,
    #[serde(default)]
    pub caps: Caps,
}
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Cost {
    #[serde(default)]
    pub known: bool,
    #[serde(default)]
    pub amount_usd: Option<f64>,
    #[serde(default)]
    pub basis: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct RunSummary {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub bot_id: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub terminal: bool,
    #[serde(default)]
    pub private: bool,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub started_at: Option<String>,
    #[serde(default)]
    pub ended_at: Option<String>,
    #[serde(default)]
    pub stop_reason: Option<String>,
    #[serde(default)]
    pub pending_approval_id: Option<String>,
    #[serde(default)]
    pub event_cursor: u32,
    #[serde(default)]
    pub cost: Cost,
    #[serde(default)]
    pub execution_mode: String,
    #[serde(default)]
    pub verification: Option<Value>,
    #[serde(default)]
    pub persistent_state: Option<Value>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ApprovalJoin {
    #[serde(default)]
    pub approval_id: String,
    #[serde(default)]
    pub source_approval_id: String,
    #[serde(default)]
    pub requested_run_seq: u32,
    #[serde(default)]
    pub decision: Option<String>,
    #[serde(default)]
    pub option_id: Option<String>,
    #[serde(default)]
    pub decided_by: Option<String>,
    #[serde(default)]
    pub decided_run_seq: Option<u32>,
    #[serde(default)]
    pub correlation: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ReceiptJoin {
    #[serde(default)]
    pub receipt_id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub source_form: String,
    #[serde(default)]
    pub outcome: String,
    #[serde(default)]
    pub approval_id: Option<String>,
    #[serde(default)]
    pub run_seq: u32,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ToolCallJoin {
    #[serde(default)]
    pub tool_call_id: String,
    #[serde(default)]
    pub tool_name: String,
    #[serde(default)]
    pub proposed_run_seq: u32,
    #[serde(default)]
    pub approval: Option<ApprovalJoin>,
    #[serde(default)]
    pub receipt: Option<ReceiptJoin>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct RunDetail {
    #[serde(default)]
    pub run: RunSummary,
    #[serde(default)]
    pub events: Vec<serde_json::Value>,
    #[serde(default)]
    pub unmapped: Vec<serde_json::Value>,
    #[serde(default)]
    pub tool_calls: Vec<ToolCallJoin>,
    #[serde(default)]
    pub next_cursor: Option<u32>,
    #[serde(default)]
    pub run_cap_usd: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpendSummary {
    pub today_usd: Option<f64>,
    pub today_unknown: bool,
    pub day_cap_usd: Option<f64>,
    pub cost_records: usize,
    pub unpriced_records: usize,
}

impl SpendSummary {
    pub fn label(&self) -> String {
        let spent = match self.today_usd {
            Some(value) if self.today_unknown => format!("${value:.2} plus unpriced"),
            Some(value) => format!("${value:.2}"),
            None => "unknown".to_string(),
        };
        match self.day_cap_usd {
            Some(cap) => format!("today {spent} of ${cap:.2}"),
            None => format!("today {spent}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_view_accepts_null_bot_model_zdr_from_daemon() {
        let view: SetupView = serde_json::from_value(serde_json::json!({
            "setup_complete": false,
            "provider": {"connected": false, "key_present": null},
            "workspace": {"path": "/tmp/ws", "exists": true},
            "default_workspace": {"path": "/home/user/Hutch", "exists": true},
            "bot": {
                "id": "default",
                "configured": true,
                "name": "Hutch",
                "model": {"sticky": true, "provider": "openrouter", "model": "deepseek-v4-flash", "zdr": null}
            }
        }))
        .expect("setup view");
        assert!(!view.setup_complete);
        let bot = view.bot.expect("bot");
        assert!(bot.configured);
        assert!(!bot.model.expect("model").zdr);
    }
}
