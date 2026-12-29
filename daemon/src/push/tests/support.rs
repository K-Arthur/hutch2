use std::path::PathBuf;

use crate::json::Json;
use crate::policy::{Approval, ApprovalState};

pub struct Dir(pub PathBuf);

impl Dir {
    pub fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "hutch-push-unit-{name}-{}-{}",
            std::process::id(),
            crate::time::unix_millis()
        ));
        std::fs::create_dir_all(&path).expect("temp dir");
        Self(path)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn approval() -> Approval {
    Approval {
        id: "hutch-approval-1".to_string(),
        run_id: "run-1".to_string(),
        session_id: None,
        state: ApprovalState::Pending,
        action_class: "delete".to_string(),
        action_tool: "shell".to_string(),
        target_kind: "command".to_string(),
        target_value: "SECRET-TARGET-VALUE".to_string(),
        command: Some("SECRET-COMMAND-TEXT".to_string()),
        summary: "command: rm -f disposable.txt\nwith SECRET-PROMPT".to_string(),
        summary_truncated: false,
        cost_so_far: hutch_policy::Money::unknown(),
        backend: "zeroclaw".to_string(),
        source_approval_id: "source-1".to_string(),
        correlated_tool_call_id: None,
        options: vec!["approve_once".to_string(), "deny".to_string()],
        requested_at: "2026-12-16T00:00:00Z".to_string(),
        expires_at: "2026-12-16T00:30:00Z".to_string(),
        decided_at: None,
        decided_by: None,
        decision: None,
        standing_rule_id: None,
        policy_reason: None,
        decision_id: None,
        intent_flag: None,
        kind: None,
        computer: None,
        run_seq: 1,
        store_seq: 1,
    }
}

pub fn service_account_text(key: &str) -> String {
    Json::object(vec![
        ("project_id", Json::string("hutch-test")),
        (
            "client_email",
            Json::string("push@hutch-test.iam.gserviceaccount.com"),
        ),
        ("private_key", Json::string(key)),
        (
            "token_uri",
            Json::string("https://oauth2.googleapis.com/token"),
        ),
    ])
    .to_string()
}
