use std::path::Path;
use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::policy::PolicyGate;
use hutch_daemon::store::{EventType, NonTokenCostInput, RecordDraft, RunStart, Source, Store};
use hutch_daemon::supervisor::paths;

pub const SESSION: &str = "sess-caps";
const T1_COST_USD: f64 = 0.0001240772;
const T2_COST_USD: f64 = 0.0000349648;

pub fn seeded_store(app_data: &Path) -> Store {
    let store = Store::open(paths::transcript_path(app_data)).expect("open transcript store");
    for (run_id, occurred_at, class, cost_usd) in [
        ("run-caps-t1", "2026-12-11T13:15:24Z", "other", T1_COST_USD),
        ("run-caps-t2", "2026-12-11T13:15:42Z", "delete", T2_COST_USD),
    ] {
        start_run(&store, run_id, occurred_at);
        append_approval_class(&store, run_id, occurred_at, class);
        append_tick(&store, run_id, occurred_at, cost_usd);
    }
    drop(store);
    Store::open(paths::transcript_path(app_data)).expect("reopen transcript store")
}

fn start_run(store: &Store, run_id: &str, occurred_at: &str) {
    store
        .start_run(RunStart {
            run_id: run_id.to_string(),
            session_id: Some(SESSION.to_string()),
            prompt: "capped task".to_string(),
            bot_id: "default".to_string(),
            backend: "zeroclaw".to_string(),
            provider: "openrouter.default".to_string(),
            model: "deepseek/deepseek-v4.1-flash-1017".to_string(),
            routing_chain: vec!["openrouter.default/deepseek/deepseek-v4.1-flash-1017".to_string()],
            routing_index: 0,
            turn: 1,
            occurred_at: occurred_at.to_string(),
        })
        .expect("start run");
}

fn append_tick(store: &Store, run_id: &str, occurred_at: &str, cost_usd: f64) {
    let cost = NonTokenCostInput {
        cost_id: "cost-caps",
        model: "deepseek/deepseek-v4.1-flash-1017",
        provider: "openrouter.default",
        serving_endpoint: Some("Sail Research"),
        known_usd: Some(cost_usd),
        provider_cost_usd: Some(cost_usd),
    };
    let (cost_json, _) = cost.record();
    let payload = Json::object(vec![
        ("cost", cost_json),
        ("run_total_usd", Json::from(cost_usd)),
        ("session_total_usd", Json::from(cost_usd)),
    ]);
    store
        .append(RecordDraft::new(
            EventType::BudgetTick,
            run_id,
            occurred_at,
            Source::hutch("test"),
            payload,
        ))
        .expect("append budget tick");
}

fn append_approval_class(store: &Store, run_id: &str, occurred_at: &str, class: &str) {
    let payload = Json::object(vec![
        ("approval_id", Json::string(format!("approval-{run_id}"))),
        ("source_approval_id", Json::string("approval-source")),
        ("correlated_tool_call_id", Json::Null),
        (
            "action",
            Json::object(vec![
                ("class", Json::string(class)),
                ("tool", Json::string("shell")),
            ]),
        ),
        (
            "target",
            Json::object(vec![
                ("kind", Json::string("command")),
                ("value", Json::string("rm -f disposable.txt")),
            ]),
        ),
        ("command", Json::string("rm -f disposable.txt")),
        ("summary", Json::string("command: rm -f disposable.txt")),
        ("summary_truncated", Json::from(false)),
        (
            "cost_so_far",
            Json::object(vec![
                ("known", Json::from(false)),
                ("amount_usd", Json::Null),
                ("basis", Json::string("unknown")),
            ]),
        ),
        (
            "options",
            Json::Array(vec![Json::string("approve_once"), Json::string("deny")]),
        ),
        ("expires_at", Json::string("2026-12-11T14:15:42Z")),
    ]);
    store
        .append(
            RecordDraft::new(
                EventType::ApprovalRequested,
                run_id,
                occurred_at,
                Source::hutch("test"),
                payload,
            )
            .with_session(SESSION),
        )
        .expect("append approval.requested");
}

pub fn gate(app_data: &Path, workspace: &Path, store: Arc<Store>, caps: &str) -> PolicyGate {
    std::fs::create_dir_all(workspace).expect("workspace");
    let policy_dir = app_data.join("policy");
    std::fs::create_dir_all(&policy_dir).expect("policy dir");
    let policy = format!(
        r#"{{
          "policy_version": "1.0.0",
          "workspace": "{}",
          "park_ttl_seconds": 60,
          "barred_classes": ["sign"],
          "allowlists": {{
            "paths": [{{"id": "ws", "value": "{}", "auto_allow": false}}],
            "commands": [{{"id": "rm", "value": "rm", "auto_allow": false}}]
          }},
          "caps": {caps}
        }}"#,
        workspace.display(),
        workspace.display()
    );
    std::fs::write(policy_dir.join("policy.json"), policy).expect("policy file");
    PolicyGate::open(app_data, store).expect("policy gate")
}

pub fn permission(session: &str, tool: &str, summary: &str) -> Json {
    Json::object(vec![
        ("sessionId", Json::string(session)),
        (
            "options",
            Json::Array(vec![
                Json::object(vec![
                    ("kind", Json::string("allow_once")),
                    ("optionId", Json::string("allow-once")),
                ]),
                Json::object(vec![
                    ("kind", Json::string("reject_once")),
                    ("optionId", Json::string("reject-once")),
                ]),
            ]),
        ),
        (
            "toolCall",
            Json::object(vec![
                ("toolCallId", Json::string("approval-cap")),
                ("rawInput", Json::object(vec![("tool", Json::string(tool))])),
                (
                    "content",
                    Json::Array(vec![Json::object(vec![(
                        "content",
                        Json::object(vec![("text", Json::string(summary))]),
                    )])]),
                ),
            ]),
        ),
    ])
}
