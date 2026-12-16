use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use serde::Deserialize;

use crate::app::Screen;
use crate::model::RunDetail;
use crate::work::approval::ApprovalView;
use crate::work::rules::StandingRule;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityPane {
    Stream,
    Rules,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunPane {
    Steps,
    Receipts,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapsEdit {
    pub per_run: String,
    pub per_day: String,
    pub field: usize,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleEdit {
    pub rule_id: String,
    pub action_class: String,
    pub scope_kind: String,
    pub scope_value: String,
    pub expires_at: String,
    pub max_uses: String,
    pub field: usize,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Overlay {
    None,
    Help,
    Palette {
        filter: String,
        selected: usize,
    },
    Switcher {
        selected: usize,
    },
    Spend {
        scroll: usize,
        form: Option<CapsEdit>,
    },
    GoTo {
        selected: usize,
    },
    Record {
        approval_id: String,
        scroll: usize,
    },
    RuleEdit(RuleEdit),
    RunRecord {
        run_id: String,
        scroll: usize,
    },
    Receipt {
        run_id: String,
        receipt_id: String,
        scroll: usize,
    },
    FullDiff {
        run_id: String,
        scroll: usize,
    },
}

#[derive(Clone, Debug)]
pub struct WorkState {
    pub approvals: Vec<ApprovalView>,
    pub approvals_loaded: bool,
    pub approvals_error: Option<String>,
    pub rules: Vec<StandingRule>,
    pub rules_loaded: bool,
    pub rules_error: Option<String>,
    pub details: BTreeMap<String, RunDetail>,
    pub detail_errors: BTreeMap<String, String>,
    pub refusals: HashMap<String, String>,
    pub inflight: HashMap<String, String>,
    pub batch_setting: bool,
    pub batch_setting_error: Option<String>,
    pub batch_selected: usize,
    pub rule_selected: usize,
    pub rule_confirm: Option<String>,
    pub activity_selected: usize,
    pub activity_focus: ActivityPane,
    pub run_detail_run: Option<String>,
    pub step_selected: usize,
    pub receipt_selected: usize,
    pub run_focus: RunPane,
    pub return_screen: Screen,
    pub diff_run: Option<String>,
    pub diff_scroll: usize,
    pub help_scroll: usize,
    pub pending_focus_approval: Option<String>,
}

impl Default for WorkState {
    fn default() -> Self {
        Self {
            approvals: Vec::new(),
            approvals_loaded: false,
            approvals_error: None,
            rules: Vec::new(),
            rules_loaded: false,
            rules_error: None,
            details: BTreeMap::new(),
            detail_errors: BTreeMap::new(),
            refusals: HashMap::new(),
            inflight: HashMap::new(),
            batch_setting: true,
            batch_setting_error: None,
            batch_selected: 0,
            rule_selected: 0,
            rule_confirm: None,
            activity_selected: 0,
            activity_focus: ActivityPane::Stream,
            run_detail_run: None,
            step_selected: 0,
            receipt_selected: 0,
            run_focus: RunPane::Steps,
            return_screen: Screen::Chat,
            diff_run: None,
            diff_scroll: 0,
            help_scroll: 0,
            pending_focus_approval: None,
        }
    }
}

#[derive(Deserialize)]
struct BatchSettingsFile {
    batch_low_risk: bool,
}

pub fn load_batch_setting(app_data: &Path) -> Result<bool, String> {
    if app_data.as_os_str().is_empty() {
        return Ok(true);
    }
    let path = app_data.join("desktop").join("approvals-settings.json");
    match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<BatchSettingsFile>(&text)
            .map(|file| file.batch_low_risk)
            .map_err(|error| format!("read {}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(format!("read {}: {error}", path.display())),
    }
}

impl WorkState {
    pub fn refresh_batch_setting(&mut self, app_data: &Path) {
        match load_batch_setting(app_data) {
            Ok(value) => {
                self.batch_setting = value;
                self.batch_setting_error = None;
            }
            Err(error) => {
                self.batch_setting = false;
                self.batch_setting_error = Some(error);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_batch_setting_defaults_on_and_malformed_fails_closed_with_error() {
        let base = std::env::temp_dir().join(format!("hutch-tui-batch-{}", std::process::id()));
        let missing = base.join("missing");
        assert_eq!(load_batch_setting(&missing), Ok(true));
        let directory = base.join("desktop");
        fs::create_dir_all(&directory).expect("dir");
        fs::write(
            directory.join("approvals-settings.json"),
            "{\"batch_low_risk\":false}\n",
        )
        .expect("write");
        assert_eq!(load_batch_setting(&base), Ok(false));
        fs::write(directory.join("approvals-settings.json"), "not json").expect("write");
        let error = load_batch_setting(&base).expect_err("error");
        assert!(error.contains("approvals-settings.json"));
        let _ = fs::remove_dir_all(&base);
    }
}
