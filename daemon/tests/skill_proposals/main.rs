#[path = "../support/mod.rs"]
mod support;

mod adversarial;
mod cli;
mod dispositions;
mod expiry;
mod harness;
mod harness_support;
mod memory_and_edit;
mod run_types;
mod skills_edit;
mod skills_flow;

fn direct_write_decision(
    gate: &hutch_daemon::policy::PolicyGate,
    target: &std::path::Path,
) -> hutch_policy::PolicyDecision {
    use hutch_daemon::policy::{GateOutcome, bridge};
    let permission = bridge::AcpPermission {
        session_id: Some("sess-direct".to_string()),
        source_approval_id: "approval-direct-1".to_string(),
        tool: "write_file".to_string(),
        summary: format!("path: {}", target.display()),
        summary_truncated: false,
        option_ids: vec!["allow-once".to_string(), "reject-once".to_string()],
        option_kinds: vec!["allow_once".to_string(), "reject_once".to_string()],
        raw_input: hutch_daemon::json::Json::object(vec![(
            "tool",
            hutch_daemon::json::Json::string("write_file"),
        )]),
    };
    match gate
        .evaluate(
            &permission,
            "run-direct-write",
            &hutch_daemon::time::now_rfc3339(),
        )
        .expect("evaluate")
    {
        GateOutcome::Immediate(decision) => decision,
        GateOutcome::Parked { decision, .. } => decision,
    }
}

fn direct_write_fixture(
    app_data: &std::path::Path,
) -> (
    std::sync::Arc<hutch_daemon::store::Store>,
    hutch_daemon::policy::PolicyGate,
) {
    use hutch_daemon::policy::PolicyGate;
    use hutch_daemon::store::{RunStart, Store};
    let store = std::sync::Arc::new(
        Store::open(hutch_daemon::supervisor::paths::transcript_path(app_data)).expect("store"),
    );
    store
        .start_run(RunStart {
            run_id: "run-direct-write".to_string(),
            session_id: Some("sess-direct".to_string()),
            prompt: "edit my skill".to_string(),
            bot_id: "default".to_string(),
            backend: "zeroclaw".to_string(),
            provider: "provider".to_string(),
            model: "model".to_string(),
            routing_chain: Vec::new(),
            routing_index: 0,
            turn: 1,
            occurred_at: hutch_daemon::time::now_rfc3339(),
        })
        .expect("run start");
    let gate = PolicyGate::open(app_data, std::sync::Arc::clone(&store)).expect("gate");
    (store, gate)
}

#[test]
fn direct_file_writes_to_skills_or_memory_are_refused() {
    use hutch_daemon::json::Json;

    let harness = harness::Harness::new("proposal-direct-write", 60);
    let app_data = harness.app_data();
    let (store, gate) = direct_write_fixture(app_data);
    for target in [
        app_data.join("skills/direct/SKILL.md"),
        app_data.join("memory/bots/default.md"),
    ] {
        let decision = direct_write_decision(&gate, &target);
        assert_eq!(decision.decision.as_str(), "deny");
        assert_eq!(decision.reason_code.as_str(), "denied_permission_tier");
        assert!(decision.explanation.contains("propose"));
    }
    assert!(!app_data.join("skills/direct/SKILL.md").exists());
    assert!(!app_data.join("memory/bots/default.md").exists());
    let records = store.records().expect("records");
    let decisions = records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("policy.decision"))
        .count();
    assert_eq!(decisions, 2, "direct write refusals must be recorded");
}
