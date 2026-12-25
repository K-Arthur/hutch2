//! State model for the TUI Creator Studio screen: render jobs (with live SSE
//! progress), filterable content schedule queue, and built-in workflows.

use serde_json::Value;

pub const STATE_FILTERS: [&str; 8] = [
    "all",
    "idea",
    "draft",
    "review",
    "scheduled",
    "published",
    "inbox_draft",
    "failed",
];
pub const PLATFORM_FILTERS: [&str; 5] = ["all", "youtube", "instagram", "tiktok", "other"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CreatorPane {
    #[default]
    Jobs,
    Queue,
    Workflows,
    Plan,
    Check,
    Style,
}

impl CreatorPane {
    /// Panes 4 to 6 read their data only when opened.
    pub fn reads_plans(self) -> bool {
        matches!(self, Self::Plan | Self::Check | Self::Style)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CreatorJob {
    pub job_id: String,
    pub output: String,
    pub state: String,
    pub percent: f64,
    pub fps: f64,
    pub eta_seconds: f64,
    pub encoder: String,
    pub error: String,
    pub verified: bool,
}

impl CreatorJob {
    pub fn is_active(&self) -> bool {
        matches!(self.state.as_str(), "queued" | "probing" | "rendering")
    }

    pub fn from_json(value: &Value) -> Self {
        let state = str_field(value, "state", "queued");
        let percent = value
            .get("percent")
            .and_then(Value::as_f64)
            .unwrap_or(if state == "completed" { 100.0 } else { 0.0 });
        let error = value
            .get("error")
            .and_then(|err| err.get("message").and_then(Value::as_str).or(err.as_str()))
            .unwrap_or("")
            .to_string();
        let verified = value
            .get("verification")
            .and_then(|v| v.get("ok"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Self {
            job_id: str_field(value, "job_id", ""),
            output: str_field(value, "output", ""),
            state,
            percent: percent.clamp(0.0, 100.0),
            fps: value.get("fps").and_then(Value::as_f64).unwrap_or(0.0),
            eta_seconds: value
                .get("eta_seconds")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
            encoder: str_field(value, "encoder", ""),
            error,
            verified,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatorQueueItem {
    pub plan_id: String,
    pub campaign: String,
    pub item_id: String,
    pub platform: String,
    pub state: String,
    pub approval_state: String,
    pub title: String,
    pub scheduled_for: String,
    pub media_path: String,
    pub content_hash: String,
    /// TikTok delivery: `inbox` (draft in the app) or `direct`; empty elsewhere.
    pub publish_mode: String,
    /// Why the last publish attempt failed or was missed; empty when it did not.
    pub failure: String,
}

impl CreatorQueueItem {
    pub fn from_json(plan_id: &str, campaign: &str, value: &Value) -> Self {
        let copy = value.get("copy");
        let title = copy
            .and_then(|c| {
                c.get("title")
                    .or_else(|| c.get("text"))
                    .or_else(|| c.get("description"))
            })
            .and_then(Value::as_str)
            .unwrap_or("Untitled post")
            .to_string();
        let approval_state = value
            .get("approval")
            .and_then(|a| a.get("state"))
            .and_then(Value::as_str)
            .unwrap_or("pending")
            .to_string();
        let media_path = value
            .get("media")
            .and_then(|m| m.get("path"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let failure = value
            .get("provider")
            .and_then(|p| p.get("last_error"))
            .filter(|err| err.is_object())
            .map(|err| {
                let code = err.get("code").and_then(Value::as_str).unwrap_or("");
                let message = err.get("message").and_then(Value::as_str).unwrap_or("");
                match (code.is_empty(), message.is_empty()) {
                    (false, false) => format!("{code}: {message}"),
                    (true, false) => message.to_string(),
                    _ => code.to_string(),
                }
            })
            .unwrap_or_default();
        Self {
            plan_id: plan_id.to_string(),
            campaign: campaign.to_string(),
            publish_mode: str_field(value, "publish_mode", ""),
            failure,
            item_id: str_field(value, "item_id", ""),
            platform: str_field(value, "platform", ""),
            state: str_field(value, "state", "idea"),
            approval_state,
            title,
            scheduled_for: str_field(value, "scheduled_for", "unscheduled"),
            media_path,
            content_hash: str_field(value, "content_hash", ""),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatorWorkflow {
    pub id: String,
    pub name: String,
    pub stages: Vec<String>,
}

impl CreatorWorkflow {
    pub fn from_json(value: &Value) -> Self {
        let stages = value
            .get("stages")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        Self {
            id: str_field(value, "id", ""),
            name: str_field(value, "name", ""),
            stages,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct CreatorSnapshot {
    pub jobs: Vec<CreatorJob>,
    pub queue: Vec<CreatorQueueItem>,
    pub workflows: Vec<CreatorWorkflow>,
    pub project_count: usize,
}

#[derive(Clone, Debug, Default)]
pub struct CreatorView {
    pub pane: CreatorPane,
    pub loaded: bool,
    pub error: Option<String>,
    pub stream_active: bool,
    pub jobs: Vec<CreatorJob>,
    pub queue: Vec<CreatorQueueItem>,
    pub workflows: Vec<CreatorWorkflow>,
    pub project_count: usize,
    pub job_selected: usize,
    pub queue_selected: usize,
    pub workflow_selected: usize,
    pub state_filter: usize,
    pub platform_filter: usize,
    pub plan: crate::work::creator_flow::PlanView,
}

impl CreatorView {
    pub fn apply_snapshot(&mut self, snap: CreatorSnapshot) {
        self.loaded = true;
        self.error = None;
        self.jobs = snap.jobs;
        self.queue = snap.queue;
        self.workflows = snap.workflows;
        self.project_count = snap.project_count;
        self.clamp_selection();
    }

    pub fn has_active_jobs(&self) -> bool {
        self.jobs.iter().any(CreatorJob::is_active)
    }

    pub fn state_filter_name(&self) -> &'static str {
        STATE_FILTERS[self.state_filter % STATE_FILTERS.len()]
    }

    /// The selected queue row, after the filters are applied.
    pub fn selected_item(&self) -> Option<&CreatorQueueItem> {
        self.filtered_queue().into_iter().nth(self.queue_selected)
    }

    pub fn platform_filter_name(&self) -> &'static str {
        PLATFORM_FILTERS[self.platform_filter % PLATFORM_FILTERS.len()]
    }

    pub fn cycle_state_filter(&mut self) {
        self.state_filter = (self.state_filter + 1) % STATE_FILTERS.len();
        self.queue_selected = 0;
    }

    pub fn cycle_platform_filter(&mut self) {
        self.platform_filter = (self.platform_filter + 1) % PLATFORM_FILTERS.len();
        self.queue_selected = 0;
    }

    pub fn filtered_queue(&self) -> Vec<&CreatorQueueItem> {
        let sf = self.state_filter_name();
        let pf = self.platform_filter_name();
        self.queue
            .iter()
            .filter(|item| {
                let state_ok = match sf {
                    "all" => true,
                    "failed" => matches!(item.state.as_str(), "failed" | "missed"),
                    "scheduled" => matches!(item.state.as_str(), "scheduled" | "publishing"),
                    "inbox_draft" => item.state == "drafted_in_app",
                    other => item.state == other,
                };
                let plat_ok = pf == "all"
                    || (pf == "other"
                        && !item.platform.starts_with("youtube")
                        && !item.platform.starts_with("instagram")
                        && !item.platform.starts_with("tiktok"))
                    || item.platform.starts_with(pf);
                state_ok && plat_ok
            })
            .collect()
    }

    pub fn apply_media_event(&mut self, name: &str, data: &Value) {
        if name != "media.job" {
            return;
        }
        let updated = CreatorJob::from_json(data);
        if updated.job_id.is_empty() {
            return;
        }
        if let Some(slot) = self.jobs.iter_mut().find(|j| j.job_id == updated.job_id) {
            *slot = updated;
        } else {
            self.jobs.insert(0, updated);
        }
        self.clamp_selection();
    }

    pub fn clamp_selection(&mut self) {
        self.job_selected = self.job_selected.min(self.jobs.len().saturating_sub(1));
        let q_len = self.filtered_queue().len();
        self.queue_selected = self.queue_selected.min(q_len.saturating_sub(1));
        self.workflow_selected = self
            .workflow_selected
            .min(self.workflows.len().saturating_sub(1));
    }
}

fn str_field(value: &Value, key: &str, default: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or(default)
        .to_string()
}
