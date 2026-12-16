use std::collections::HashSet;

use serde::Deserialize;
use serde_json::Value;

use crate::model::{RunDetail, RunSummary};

pub const PRIVATE_FRAME_LABEL: &str = "Private, not saved";
pub const PRIVATE_DISCLAIMER: &str =
    "Nothing typed here is saved. Approval content is dropped when the run ends.";
pub const PRIVATE_UNSAVED_HINT: &str = "nothing typed here is saved";

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct PrivateModelView {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub provider_name: String,
    #[serde(default)]
    pub provider_kind: String,
    #[serde(default)]
    pub local: bool,
    #[serde(default)]
    pub fully_private: bool,
    #[serde(default)]
    pub warning: Option<String>,
    #[serde(default)]
    pub local_option: String,
}

impl PrivateModelView {
    pub fn is_cloud(&self) -> bool {
        !self.local
    }

    pub fn head_line(&self) -> String {
        if self.local {
            format!(
                "{} · {} · local · fully private",
                self.model, self.provider_name
            )
        } else {
            format!(
                "{} · {} · cloud · not private from {}",
                self.model, self.provider_name, self.provider_name
            )
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct PrivateSession {
    pub model: Option<PrivateModelView>,
    pub model_error: Option<String>,
    pub model_loaded: bool,
    pub loading_model: bool,
    pub prompt: String,
    pub run: Option<RunSummary>,
    pub records: Vec<Value>,
    pub detail: Option<RunDetail>,
    pub sending: bool,
    pub cancel_requested: bool,
    pub stream_error: Option<String>,
    pub stream_focus: Option<usize>,
    pub collapsed: HashSet<usize>,
    pub expanded: HashSet<usize>,
}

impl PrivateSession {
    pub fn open(&mut self, loading: bool) {
        *self = Self {
            loading_model: loading,
            ..Self::default()
        };
    }

    pub fn close(&mut self) {
        *self = Self::default();
    }

    pub fn active_run(&self) -> Option<&RunSummary> {
        self.run.as_ref().filter(|run| !run.terminal)
    }

    pub fn state(&self) -> &str {
        if self.cancel_requested {
            return "cancelling";
        }
        match &self.run {
            Some(run) => run.state.as_str(),
            None if self.sending => "starting",
            None => "idle",
        }
    }

    pub fn run_id(&self) -> Option<&str> {
        self.run.as_ref().map(|run| run.id.as_str())
    }

    pub fn start_run(&mut self, prompt: String) {
        self.prompt = prompt;
        self.run = None;
        self.records.clear();
        self.detail = None;
        self.sending = true;
        self.cancel_requested = false;
        self.stream_error = None;
        self.stream_focus = None;
        self.collapsed.clear();
        self.expanded.clear();
    }

    pub fn apply_created(&mut self, run: RunSummary) {
        self.sending = false;
        if self.prompt.trim().is_empty() {
            self.prompt = run.prompt.clone();
        }
        self.run = Some(run);
        self.records.clear();
        self.detail = None;
        self.stream_focus = None;
        self.collapsed.clear();
        self.expanded.clear();
        self.stream_error = None;
        self.cancel_requested = false;
    }

    pub fn apply_detail(&mut self, detail: RunDetail) {
        if self.prompt.trim().is_empty() {
            self.prompt = detail.run.prompt.clone();
        }
        let mut run = detail.run.clone();
        if run.prompt.trim().is_empty() {
            run.prompt = self.prompt.clone();
        }
        self.run = Some(run);
        self.detail = Some(detail);
    }

    pub fn push_stream_record(&mut self, record: Value) {
        let seq = record.get("run_seq").and_then(Value::as_u64);
        if let Some(seq) = seq
            && self
                .records
                .iter()
                .any(|item| item.get("run_seq").and_then(Value::as_u64) == Some(seq))
        {
            return;
        }
        self.records.push(record);
        self.records
            .sort_by_key(|item| item.get("run_seq").and_then(Value::as_u64).unwrap_or(0));
    }
}
