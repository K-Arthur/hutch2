//! `allow_run` is a run-scoped computer site grant, never a standing rule.
#[path = "support/mod.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::policy::{ActionProposal, GateOutcome, PolicyGate};
use hutch_daemon::store::{RunStart, Store};
use hutch_daemon::supervisor::paths;
use support::TestDir;

struct Fixture {
    _dir: TestDir,
    app_data: PathBuf,
}

fn fixture(name: &str) -> Fixture {
    let dir = TestDir::new(name);
    let app_data = dir.app_data();
    let workspace = app_data.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    std::fs::create_dir_all(app_data.join("policy/profiles")).expect("policy dir");
    let policy = format!(
        r#"{{"policy_version":"1.0.0","workspace":"{}","park_ttl_seconds":60,"barred_classes":["sign"],"allowlists":{{"paths":[],"commands":[],"domains":[{{"id":"stub","value":"127.0.0.1","private":true,"auto_allow":false}}]}},"caps":{{}},"profile_by_bot":{{}}}}"#,
        workspace.display()
    );
    std::fs::write(app_data.join("policy/policy.json"), policy).expect("policy file");
    support::write_agent_with_tools(&app_data, "bot-1", &workspace, &["hutch.computer_click"]);
    allow_local_site(&app_data);
    Fixture {
        _dir: dir,
        app_data,
    }
}

/// An assistant needs its own allowed site before a browser action reaches
/// the policy's park path.
fn allow_local_site(app_data: &Path) {
    let site = Json::object(vec![
        ("value", Json::string("127.0.0.1")),
        ("include_subdomains", Json::from(false)),
        ("added_at", Json::string("2026-12-20T00:00:00Z")),
    ]);
    let patch = Json::object(vec![("allowed_domains", Json::Array(vec![site]))]);
    hutch_daemon::bots::patch_from_json(app_data, "bot-1", &patch).expect("agent site");
}

fn store_of(app_data: &Path) -> Arc<Store> {
    Arc::new(Store::open(paths::transcript_path(app_data)).expect("store"))
}

fn start_computer_run(store: &Store) {
    store
        .start_run(RunStart {
            run_id: "run-computer".to_string(),
            session_id: Some("sess-1".to_string()),
            prompt: "check the oak desk".to_string(),
            bot_id: "bot-1".to_string(),
            backend: "zeroclaw".to_string(),
            provider: "provider".to_string(),
            model: "model".to_string(),
            routing_chain: Vec::new(),
            routing_index: 0,
            turn: 1,
            occurred_at: "2026-12-12T00:00:00Z".to_string(),
        })
        .expect("start run");
}

fn computer_proposal() -> ActionProposal {
    ActionProposal {
        action: hutch_policy::Action {
            class: hutch_policy::ActionClass::Network,
            tool: "hutch.computer_click".to_string(),
            target: hutch_policy::Target {
                kind: hutch_policy::TargetKind::Url,
                value: "http://127.0.0.1:8080/item/42".to_string(),
                display: None,
            },
            intent: "check the oak desk".to_string(),
            content_summary: Some("click button \"Add to cart\"".to_string()),
            recipients: Vec::new(),
            attachments: Vec::new(),
            amount: None,
            reversible: false,
        },
        summary: "click button \"Add to cart\"".to_string(),
        summary_truncated: false,
        source_approval_id: "bridge-1".to_string(),
        correlated_tool_call_id: Some("bridge-1".to_string()),
    }
}

fn computer_payload() -> Json {
    Json::object(vec![
        (
            "sentence",
            Json::string("Click \u{201c}Add to cart\u{201d} on 127.0.0.1"),
        ),
        ("class", Json::string("network")),
        ("actor", Json::string("Bot bot-1")),
        ("intent", Json::string("check the oak desk")),
        (
            "target",
            Json::object(vec![
                ("role", Json::string("button")),
                ("name", Json::string("Add to cart")),
                ("url", Json::string("http://127.0.0.1:8080/item/42")),
            ]),
        ),
        ("box", Json::Null),
        ("screenshot", Json::Null),
    ])
}

#[test]
fn a_computer_approval_offers_allow_run_and_the_grant_ends_with_the_run() {
    let fixture = fixture("gate-computer-allow-run");
    let store = store_of(&fixture.app_data);
    start_computer_run(&store);
    let gate = PolicyGate::open(&fixture.app_data, Arc::clone(&store)).expect("gate");
    let proposal = computer_proposal();
    let payload = computer_payload();
    let calls = std::cell::Cell::new(0);
    let now = hutch_daemon::time::now_rfc3339();
    let outcome = gate
        .evaluate_action_previewed("run-computer", &proposal, &now, || {
            calls.set(calls.get() + 1);
            Some(payload.clone())
        })
        .expect("evaluate computer action");
    let GateOutcome::Parked { approval, .. } = outcome else {
        panic!("a new computer click on an auto-allow-off site must park");
    };
    assert_eq!(approval.kind.as_deref(), Some("computer"));
    assert_eq!(approval.computer, Some(payload));
    assert!(approval.options.iter().any(|option| option == "allow_run"));
    assert!(
        !approval
            .options
            .iter()
            .any(|option| option == "approve_class")
    );
    assert_eq!(calls.get(), 1, "preview prepared once for the park");
    let decided = gate
        .decide_with_rule(&approval.id, "allow_run", "client", None)
        .expect("allow run");
    assert_eq!(decided.decision.as_deref(), Some("allow_run"));
    assert!(decided.standing_rule_id.is_none());
    let grants = gate.run_grants();
    assert_eq!(grants.len(), 1);
    assert_eq!(
        grants[0].get("domain").and_then(Json::as_str),
        Some("127.0.0.1")
    );
    let second = gate
        .evaluate_action_previewed("run-computer", &proposal, &now, || {
            panic!("an allowed run grant never prepares a picture")
        })
        .expect("evaluate granted action");
    let GateOutcome::Immediate(decision) = second else {
        panic!("the run grant must allow the next click on that site");
    };
    assert_eq!(decision.decision.as_str(), "allow");
    assert_eq!(decision.reason_code.as_str(), "allowed_by_allowlist");
    assert!(gate.end_run_grant("run-computer"));
    let again = gate
        .evaluate_action_previewed("run-computer", &proposal, &now, || Some(Json::Null))
        .expect("evaluate after end");
    assert!(matches!(again, GateOutcome::Parked { .. }));
}

fn action_proposal(
    class: hutch_policy::ActionClass,
    tool: &str,
    kind: hutch_policy::TargetKind,
    value: &str,
) -> ActionProposal {
    ActionProposal {
        action: hutch_policy::Action {
            class,
            tool: tool.to_string(),
            target: hutch_policy::Target {
                kind,
                value: value.to_string(),
                display: None,
            },
            intent: "check the oak desk".to_string(),
            content_summary: Some("a browser action".to_string()),
            recipients: Vec::new(),
            attachments: Vec::new(),
            amount: None,
            reversible: false,
        },
        summary: "a browser action".to_string(),
        summary_truncated: false,
        source_approval_id: "bridge-1".to_string(),
        correlated_tool_call_id: Some("bridge-1".to_string()),
    }
}

#[test]
fn computer_upload_and_download_never_offer_a_standing_rule_or_allow_run() {
    let download_target = "/tmp/computer/downloads/bot-1/file.txt".to_string();
    let upload = action_proposal(
        hutch_policy::ActionClass::Send,
        "hutch.computer_upload",
        hutch_policy::TargetKind::Url,
        "http://127.0.0.1:8080/form",
    );
    let write = action_proposal(
        hutch_policy::ActionClass::Write,
        "hutch.computer_download",
        hutch_policy::TargetKind::Path,
        &download_target,
    );
    let payload = computer_payload();
    for (name, proposal) in [
        ("gate-computer-upload", upload),
        ("gate-computer-download", write),
    ] {
        let fixture = fixture(name);
        let workspace = fixture.app_data.join("workspace");
        support::write_agent_with_tools(
            &fixture.app_data,
            "bot-1",
            &workspace,
            &["hutch.computer_upload", "hutch.computer_download"],
        );
        allow_local_site(&fixture.app_data);
        let store = store_of(&fixture.app_data);
        start_computer_run(&store);
        let gate = PolicyGate::open(&fixture.app_data, Arc::clone(&store)).expect("gate");
        let now = hutch_daemon::time::now_rfc3339();
        let outcome = gate
            .evaluate_action_previewed("run-computer", &proposal, &now, || Some(payload.clone()))
            .expect("evaluate computer action");
        let GateOutcome::Parked { approval, .. } = outcome else {
            panic!("{name}: expected the action to park");
        };
        assert_eq!(approval.kind.as_deref(), Some("computer"), "{name}");
        assert_eq!(approval.computer, Some(payload.clone()), "{name}");
        assert!(
            !approval
                .options
                .iter()
                .any(|o| o == "approve_class" || o == "allow_run"),
            "{name}: unexpected options {:?}",
            approval.options
        );
    }
}
