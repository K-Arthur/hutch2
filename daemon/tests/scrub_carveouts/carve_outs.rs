use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use hutch_daemon::json::Json;
use hutch_daemon::policy::PolicyGate;
use hutch_daemon::private::PrivateRuns;
use hutch_daemon::provider::SystemHttp;
use hutch_daemon::store::{RunStart, Store};
use hutch_daemon::tools::{ProposedCall, ToolExecution, ToolHost};
use hutch_policy::{Action, ActionClass, Decision, Money, Target, TargetKind};

use crate::provider::{MemoryCredentials, TestDir, open_store};

const PERMISSIVE: &str = r#"{
  "policy_version": "1.0.0",
  "workspace": "__WORKSPACE__",
  "park_ttl_seconds": 60,
  "barred_classes": [],
  "allowlists": {
    "paths": [{"id": "all", "value": "__WORKSPACE__", "auto_allow": true}],
    "commands": [{"id": "echo", "value": "echo", "auto_allow": true}]
  },
  "caps": {},
  "profile_by_bot": {}
}"#;

fn permissive_policy(app_data: &std::path::Path, workspace: &std::path::Path) {
    std::fs::create_dir_all(workspace).expect("workspace");
    std::fs::create_dir_all(app_data.join("policy")).expect("policy dir");
    let text = PERMISSIVE.replace("__WORKSPACE__", &workspace.display().to_string());
    std::fs::write(app_data.join("policy/policy.json"), text).expect("policy");
}

fn gate_fixture(name: &str) -> (TestDir, Arc<Store>, Arc<PolicyGate>) {
    let dir = TestDir::new(name);
    let app_data = dir.app_data();
    let workspace = dir.path().join("workspace");
    permissive_policy(&app_data, &workspace);
    let store = open_store(&app_data);
    store
        .start_run(RunStart {
            run_id: "run-carve".to_string(),
            session_id: Some("sess-carve".to_string()),
            prompt: "do something".to_string(),
            bot_id: "default".to_string(),
            backend: "test".to_string(),
            provider: "provider".to_string(),
            model: "model".to_string(),
            routing_chain: Vec::new(),
            routing_index: 0,
            turn: 1,
            occurred_at: hutch_daemon::time::now_rfc3339(),
        })
        .expect("start run");
    let gate = Arc::new(
        PolicyGate::open_with_checker(
            &app_data,
            Arc::clone(&store),
            Arc::new(PrivateRuns::new()),
            Arc::new(SystemHttp),
            Arc::new(MemoryCredentials::new()),
        )
        .expect("gate"),
    );
    (dir, store, gate)
}

fn action_for(class: ActionClass) -> Action {
    let (kind, value) = match class {
        ActionClass::Pay => (TargetKind::App, "shop"),
        ActionClass::Sign => (TargetKind::Other, "contract.pdf"),
        _ => (TargetKind::Path, "notes.txt"),
    };
    Action {
        class,
        tool: format!("sensitive_{}", class.as_str()),
        target: Target {
            kind,
            value: value.to_string(),
            display: None,
        },
        intent: "do something".to_string(),
        content_summary: None,
        recipients: Vec::new(),
        attachments: Vec::new(),
        amount: (class == ActionClass::Pay).then(|| Money::hutch(0.01)),
        reversible: true,
    }
}

#[test]
fn sensitive_classes_refuse_inside_tool_path_under_permissive_policy() {
    let (_dir, store, gate) = gate_fixture("carve-sensitive");
    for class in [ActionClass::Pay, ActionClass::Sign, ActionClass::Delete] {
        let called = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&called);
        let call = ProposedCall {
            run_id: "run-carve".to_string(),
            tool_call_id: format!("call-{}", class.as_str()),
            tool_name: format!("sensitive_{}", class.as_str()),
            source_ref: "hutch:test".to_string(),
            raw_input: Json::object(vec![]),
            action: action_for(class),
            summary: format!("{} action", class.as_str()),
            receipt_target: "target".to_string(),
        };
        let host = ToolHost::new(Arc::clone(&store), Arc::clone(&gate));
        let result = host
            .run(&call, move || {
                flag.store(true, Ordering::SeqCst);
                Ok(ToolExecution {
                    output: "must not run".to_string(),
                    content: Vec::new(),
                    status: "completed",
                    command: None,
                    target: None,
                    costs: Vec::new(),
                })
            })
            .expect("tool run");
        assert!(!called.load(Ordering::SeqCst), "{class} executed");
        assert!(!result.executed, "{class}");
        assert_eq!(result.decision, Decision::Deny, "{class}");
        assert_eq!(
            result.reason_code.as_str(),
            "denied_barred_class",
            "{class}"
        );
    }
    let records = store.records().expect("records");
    let text = Json::Array(records.clone()).to_string();
    assert!(!text.contains("must not run"), "{text}");
    assert!(
        !records
            .iter()
            .any(|record| record.get("type").and_then(Json::as_str) == Some("tool.executed")),
        "a sensitive class reached execution"
    );
}

#[test]
fn private_proposal_execution_is_refused_even_with_permissive_policy() {
    let dir = TestDir::new("carve-private-proposal");
    let app_data = dir.app_data();
    permissive_policy(&app_data, &dir.path().join("workspace"));
    let store = open_store(&app_data);
    let proposed = Json::object(vec![
        ("run_id", Json::string("private-run-1")),
        ("kind", Json::string("memory_edit")),
        ("content", Json::string("PRIVATE-MEMORY-WRITE")),
    ]);
    let error = hutch_daemon::proposals::apply::verify_ready(&app_data, &proposed)
        .expect_err("private proposal verify");
    assert_eq!(error.code, "private_proposal_refused");
    let error = hutch_daemon::bots::memory::apply_for_run(
        &app_data,
        &store,
        "private-run-1",
        "memory/about-you.md",
        "PRIVATE-MEMORY-WRITE",
        None,
    )
    .expect_err("private memory write");
    assert!(error.contains("private run cannot write memory"), "{error}");
    assert!(
        !app_data.join("memory/about-you.md").exists(),
        "private run wrote a memory file"
    );
}

fn revalidation_call() -> ProposedCall {
    ProposedCall {
        run_id: "run-carve".to_string(),
        tool_call_id: "call-revalidate".to_string(),
        tool_name: "hutch.computer_click".to_string(),
        source_ref: "hutch:test".to_string(),
        raw_input: Json::object(vec![]),
        action: Action {
            class: ActionClass::Write,
            tool: "hutch.computer_click".to_string(),
            target: Target {
                kind: TargetKind::Path,
                value: "/tmp/hutch-revalidate-outside-workspace".to_string(),
                display: None,
            },
            intent: "do something".to_string(),
            content_summary: Some("click Save".to_string()),
            recipients: Vec::new(),
            attachments: Vec::new(),
            amount: None,
            reversible: false,
        },
        summary: "click Save".to_string(),
        receipt_target: "hutch.computer_click".to_string(),
    }
}

fn write_revalidation_bot(dir: &TestDir) {
    let bots = dir.app_data().join("bots");
    std::fs::create_dir_all(&bots).expect("bots dir");
    let workspace = dir.path().join("workspace");
    let config = Json::object(vec![
        ("schema_version", Json::string("1.0.0")),
        ("id", Json::string("default")),
        ("name", Json::string("Default")),
        ("face", Json::string("resident-test")),
        ("job_description", Json::string("test")),
        ("persona", Json::string("test")),
        (
            "tools",
            Json::Array(vec![Json::string("hutch.computer_click")]),
        ),
        ("workspace", Json::string(workspace.to_string_lossy())),
        (
            "schedule",
            Json::object(vec![("kind", Json::string("manual"))]),
        ),
        ("triggers", Json::Array(Vec::new())),
        (
            "memory",
            Json::object(vec![("shared_with", Json::Array(Vec::new()))]),
        ),
    ]);
    std::fs::write(bots.join("default.json"), config.to_string()).expect("write bot");
}

fn wait_for_approval(gate: &PolicyGate) -> hutch_daemon::policy::Approval {
    use hutch_daemon::policy::ApprovalState;
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let pending = gate
            .approvals(Some(ApprovalState::Pending))
            .expect("pending");
        if let Some(found) = pending.into_iter().find(|item| item.run_id == "run-carve") {
            return found;
        }
        assert!(Instant::now() < deadline, "no approval was parked");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn an_approval_whose_target_changes_while_waiting_is_refused() {
    let (dir, store, gate) = gate_fixture("revalidate");
    write_revalidation_bot(&dir);
    let called = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&called);
    let revalidated = Arc::new(AtomicBool::new(false));
    let rflag = Arc::clone(&revalidated);
    let call = revalidation_call();
    let host = ToolHost::new(Arc::clone(&store), Arc::clone(&gate));
    let guard_gate = Arc::clone(&gate);
    let result = std::thread::scope(|scope| {
        let handle =
            scope.spawn(move || {
                host.run_guarded(
                    &call,
                    || {
                        rflag.store(true, Ordering::SeqCst);
                        Err("the page changed after approval: approved click Save, now click Delete"
                        .to_string())
                    },
                    || {
                        flag.store(true, Ordering::SeqCst);
                        Ok(ToolExecution {
                            output: "must not run".to_string(),
                            content: Vec::new(),
                            status: "completed",
                            command: None,
                            target: None,
                            costs: Vec::new(),
                        })
                    },
                )
            });
        let approval = wait_for_approval(&guard_gate);
        guard_gate
            .decide(&approval.id, "approve_once", "client")
            .expect("approve");
        handle.join().expect("join")
    })
    .expect("guarded run");
    assert!(
        revalidated.load(Ordering::SeqCst),
        "revalidation did not run"
    );
    assert!(!called.load(Ordering::SeqCst), "the stale action ran");
    assert!(!result.executed, "{result:?}");
    assert_eq!(result.decision, Decision::Deny, "{result:?}");
    assert_eq!(result.reason_code.as_str(), "denied_invalid_request");
    let text = result.output.unwrap_or_default();
    assert!(
        text.contains("stale") && text.contains("page changed"),
        "{text}"
    );
}

#[test]
fn private_approval_class_is_refused_inside_the_decision_path() {
    let (_dir, _store, gate) = gate_fixture("carve-private-approval");
    let error = gate
        .decide_with_rule("private-approval-1", "approve_class", "client", None)
        .expect_err("private approve_class");
    assert_eq!(error.code, "private_approval_class_not_supported");
    let rule = hutch_daemon::policy::RuleSpec {
        action_class: "write".to_string(),
        scope_kind: "action_class".to_string(),
        scope_value: "write".to_string(),
        expires_at: "2099-01-01T00:00:00Z".to_string(),
        max_uses: 1,
        send_exception: None,
    };
    let error = gate
        .decide_with_rule("private-approval-2", "approve_once", "client", Some(rule))
        .expect_err("private standing rule");
    assert_eq!(error.code, "private_approval_class_not_supported");
}
