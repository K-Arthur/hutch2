use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use crate::app::Screen;
use crate::model::RunDetail;
use crate::work::approval::ApprovalView;
use crate::work::feed::{BriefView, FeedInstructionsView, NextLook};
use crate::work::files::Deliverable;
use crate::work::models::ModelsView;
use crate::work::providers::ProvidersView;
use crate::work::routines::{DigestView, RoutineView, WatchersView};
use crate::work::rules::StandingRule;
use crate::work::search::{MemoryDoc, SearchResult};
use crate::work::t6_state::T6Work;
use crate::work::voice::VoiceView;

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
#[allow(clippy::large_enum_variant)]
pub enum Overlay {
    None,
    Help,
    Palette {
        filter: String,
        selected: usize,
    },
    Switcher {
        filter: String,
        selected: usize,
    },
    NewChat {
        selected: usize,
    },
    Actions {
        selected: usize,
    },
    Spend {
        scroll: usize,
        form: Option<CapsEdit>,
    },
    GoTo {
        selected: usize,
    },
    HandoffItems {
        chat_id: String,
        scroll: usize,
    },
    Memory {
        index: usize,
        scroll: usize,
    },
    Record {
        approval_id: String,
        scroll: usize,
    },
    RuleEdit(RuleEdit),
    RoutineEdit(crate::work::routines::RoutineEdit),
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
    Source {
        title: String,
        lines: Vec<String>,
        scroll: usize,
    },
    Deliverable {
        index: usize,
        scroll: usize,
    },
    ModelPicker {
        filter: String,
        selected: usize,
        for_next_run: bool,
    },
    PostureSwitcher {
        selected: usize,
    },
    NewBot {
        name: String,
        role: String,
        face_index: usize,
        field: usize,
        error: Option<String>,
    },
    FeedEditor {
        content: String,
        label: String,
        cursor: usize,
        field: FeedEditorField,
        version_selected: usize,
        error: Option<String>,
    },
    PrivateModelPicker {
        filter: String,
        selected: usize,
    },
    Engine {
        selected: usize,
    },
    ProviderKey {
        provider: String,
        input: String,
        error: Option<String>,
    },
    ComputerSite {
        agent: String,
        value: String,
        include_subdomains: bool,
        error: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeedEditorField {
    Content,
    Label,
    Versions,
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
    pub abc: crate::abc::AbcState,
    pub run_return: Option<Screen>,
    pub diff_run: Option<String>,
    pub diff_scroll: usize,
    pub help_scroll: usize,
    pub pending_focus_approval: Option<String>,
    pub roster_selected: usize,
    pub allbots_selected: usize,
    pub runs_selected: usize,
    pub models: Option<ModelsView>,
    pub models_selected: usize,
    pub models_persistent: bool,
    pub history_filter: String,
    pub history_selected: usize,
    pub search_query: String,
    pub search_result: SearchResult,
    pub search_selected: usize,
    pub memory_docs: Vec<MemoryDoc>,
    pub memory_error: Option<String>,
    pub spend_store_records: Vec<serde_json::Value>,
    pub voice: VoiceView,
    pub creator: crate::work::creator::CreatorView,
    pub computer: crate::work::computer::ComputerView,
    pub t5: T5Work,
    pub t6: T6Work,
}

#[derive(Clone, Debug, Default)]
pub struct T5Work {
    pub brief: Option<BriefView>,
    pub brief_error: Option<String>,
    pub brief_not_ready: Option<String>,
    pub feed_instructions: Option<FeedInstructionsView>,
    pub feed_instructions_error: Option<String>,
    pub feed_selected: usize,
    pub feed_why_open: bool,
    pub feed_why_scroll: usize,
    pub feed_watchers: WatchersView,
    pub feed_next_look: Option<NextLook>,
    pub store_records: Vec<serde_json::Value>,
    pub store_records_error: Option<String>,
    pub routines: Vec<RoutineView>,
    pub routines_all: Vec<RoutineView>,
    pub routines_filter: crate::work::routines::RoutineFilter,
    pub routines_selected: usize,
    pub routines_watchers: WatchersView,
    pub routine_files: Vec<crate::work::routines::RoutineFile>,
    pub hooks: Option<Vec<crate::work::routines::HookView>>,
    pub hook_confirm: Option<(String, char)>,
    pub digest: Option<DigestView>,
    pub digest_error: Option<String>,
    pub digest_not_ready: Option<String>,
    pub deliverables: Vec<Deliverable>,
    pub deliverables_error: Option<String>,
    pub files_selected: usize,
    pub settings_selected: usize,
    pub settings_caps_edit: Option<CapsEdit>,
    pub settings_batch_pending: Option<bool>,
    pub providers_view: Option<ProvidersView>,
    pub providers_selected: usize,
    pub providers_scroll: usize,
    pub themes_selected: usize,
    pub clock_override: Option<i64>,
}

impl std::ops::Deref for WorkState {
    type Target = T5Work;

    fn deref(&self) -> &T5Work {
        &self.t5
    }
}

impl std::ops::DerefMut for WorkState {
    fn deref_mut(&mut self) -> &mut T5Work {
        &mut self.t5
    }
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
            abc: Default::default(),
            run_return: None,
            diff_run: None,
            diff_scroll: 0,
            help_scroll: 0,
            pending_focus_approval: None,
            roster_selected: 0,
            allbots_selected: 0,
            runs_selected: 0,
            models: None,
            models_selected: 0,
            models_persistent: false,
            history_filter: String::new(),
            history_selected: 0,
            search_query: String::new(),
            search_result: SearchResult::default(),
            search_selected: 0,
            memory_docs: Vec::new(),
            memory_error: None,
            spend_store_records: Vec::new(),
            voice: VoiceView::default(),
            creator: crate::work::creator::CreatorView::default(),
            computer: crate::work::computer::ComputerView::default(),
            t5: T5Work::default(),
            t6: T6Work::default(),
        }
    }
}

pub fn load_batch_setting(app_data: &Path) -> Result<bool, String> {
    crate::work::settings::load_batch_setting(app_data)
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
    use std::fs;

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
