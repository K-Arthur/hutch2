const TEST_VAULT_KEY: &str = "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";

#[path = "support/mod.rs"]
mod support;

#[path = "mcp_lazy_support/mod.rs"]
mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hutch_daemon::bots::config as bot_config;
use hutch_daemon::bots::config::{BotConfig, MemoryConfig, Schedule};
use hutch_daemon::json::Json;
use hutch_daemon::mcp::McpRegistry;
use hutch_daemon::policy::{Approval, ApprovalState, PolicyGate};
use hutch_daemon::provider::credentials::{CredentialStore, SystemCredentials};
use hutch_daemon::scrub::SecretScrubber;
use hutch_daemon::store::{RunStart, Store};
use hutch_daemon::supervisor::paths;
use hutch_daemon::time::now_rfc3339;

use common::{SECRET, SECRET_REF, server_config};
use support::TestDir;

fn bot(id: &str, tools: &[&str]) -> BotConfig {
    BotConfig {
        id: id.to_string(),
        name: format!("Bot {id}"),
        face: "resident".to_string(),
        job_description: "jobs".to_string(),
        persona: "persona".to_string(),
        tools: tools.iter().map(|tool| tool.to_string()).collect(),
        workspace: format!("work/{id}"),
        schedule: Schedule::Manual,
        triggers: Vec::new(),
        memory: MemoryConfig::default(),
        origin: Default::default(),
        delegates: Vec::new(),
        allowed_domains: Vec::new(),
    }
}

fn write_policy(app_data: &Path) {
    let workspace = app_data.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let alpha = app_data.join("work/alpha");
    std::fs::create_dir_all(&alpha).expect("alpha");
    std::fs::create_dir_all(app_data.join("policy")).expect("policy dir");
    let policy = format!(
        r#"{{
          "policy_version":"1.0.0",
          "workspace":"{}",
          "park_ttl_seconds":60,
          "barred_classes":["sign"],
          "allowlists":{{
            "apps":[{{"id":"mcp-media","value":"media","classes":["read"],"auto_allow":false}}],
            "paths":[{{"id":"ws","value":"{}","auto_allow":true}}]
          }},
          "caps":{{}},
          "profile_by_bot":{{}}
        }}"#,
        workspace.display(),
        workspace.display()
    );
    std::fs::write(app_data.join("policy/policy.json"), policy).expect("policy");
}

fn spawn_approver(
    gate: Arc<PolicyGate>,
    decision: &'static str,
    log: &Path,
    expected_calls: usize,
) -> std::thread::JoinHandle<Approval> {
    let log = log.to_path_buf();
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            let pending = gate
                .approvals(Some(ApprovalState::Pending))
                .unwrap_or_default();
            if let Some(approval) = pending
                .iter()
                .find(|approval| approval.action_tool == "mcp.media.publish_reel")
            {
                let logged = std::fs::read_to_string(&log).unwrap_or_default();
                assert_eq!(
                    logged.matches("call publish_reel").count(),
                    expected_calls,
                    "external publish ran before approval"
                );
                return gate
                    .decide(&approval.id, decision, "test-approver")
                    .expect("decide");
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        panic!("approval for publish_reel never parked");
    })
}

fn start_run(store: &Store, run_id: &str, prompt: &str) {
    store
        .start_run(RunStart {
            run_id: run_id.to_string(),
            session_id: Some("sess-mcp".to_string()),
            prompt: prompt.to_string(),
            bot_id: "alpha".to_string(),
            backend: "zeroclaw".to_string(),
            provider: "provider".to_string(),
            model: "model".to_string(),
            routing_chain: Vec::new(),
            routing_index: 0,
            turn: 1,
            occurred_at: now_rfc3339(),
        })
        .expect("start run");
}

fn write_permission_fixture(app_data: &Path, log: &Path) {
    let path = hutch_daemon::mcp::server_path(app_data, "media");
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mcp dir");
    std::fs::write(&path, server_config(log)).expect("config");
    write_policy(app_data);
    bot_config::save(app_data, &bot("alpha", &["mcp.media.publish_reel"])).expect("alpha");
    let credentials: Arc<dyn CredentialStore> = Arc::new(
        SystemCredentials::file_store_with_master(app_data, TEST_VAULT_KEY).expect("vault"),
    );
    credentials
        .mcp_credential_store(SECRET_REF, SECRET)
        .expect("secret");
}

fn build_permission_services(
    app_data: &Path,
    workspace: PathBuf,
) -> (Arc<Store>, Arc<PolicyGate>, Arc<McpRegistry>) {
    let credentials: Arc<dyn CredentialStore> = Arc::new(
        SystemCredentials::file_store_with_master(app_data, TEST_VAULT_KEY).expect("vault"),
    );
    let store = Arc::new(Store::open(paths::transcript_path(app_data)).expect("store"));
    let gate = Arc::new(PolicyGate::open(app_data, Arc::clone(&store)).expect("gate"));
    let scrubber = Arc::new(SecretScrubber::new(app_data, Arc::clone(&credentials)));
    let registry = Arc::new(McpRegistry::new(
        app_data.to_path_buf(),
        workspace,
        credentials,
        scrubber,
    ));
    (store, gate, registry)
}

fn policy_env(
    name: &str,
) -> (
    TestDir,
    PathBuf,
    PathBuf,
    Arc<Store>,
    Arc<PolicyGate>,
    Arc<McpRegistry>,
) {
    let dir = TestDir::new(name);
    let app_data = dir.app_data();
    let workspace = app_data.join("workspace");
    let log = dir.path().join("fixture.log");
    write_permission_fixture(&app_data, &log);
    let (store, gate, registry) = build_permission_services(&app_data, workspace);
    (dir, app_data, log, store, gate, registry)
}

fn publish_call(
    store: &Arc<Store>,
    gate: &Arc<PolicyGate>,
    registry: &Arc<McpRegistry>,
    run_id: &str,
) -> hutch_daemon::tools::CallResult {
    hutch_daemon::mcp::call_tool_via(
        Arc::clone(registry),
        Arc::clone(store),
        Arc::clone(gate),
        run_id,
        "media",
        "publish_reel",
        Json::object(vec![]),
    )
    .expect("mcp call")
}

fn stored_call_count(log: &Path) -> usize {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .matches("call publish_reel")
        .count()
}

#[test]
fn external_publish_tier_parks_until_approved() {
    let (_dir, _app_data, log, store, gate, registry) = policy_env("mcp-tier-approve");
    start_run(&store, "run-publish", "publish the reel");
    let approver = spawn_approver(Arc::clone(&gate), "approve_once", &log, 0);
    let result = publish_call(&store, &gate, &registry, "run-publish");
    let approval = approver.join().expect("approver");
    assert!(result.executed, "{:?}", result.output);
    assert_eq!(result.output.as_deref(), Some("published reel"));
    assert_eq!(result.approval_id.as_deref(), Some(approval.id.as_str()));
    assert!(stored_call_count(&log) == 1);
    let detail = store.run("run-publish").expect("detail").expect("run");
    let proposed = detail
        .events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("tool.proposed"))
        .expect("proposed");
    assert_eq!(
        proposed
            .get("payload")
            .and_then(|p| p.get("raw_input"))
            .and_then(|r| r.get("permission_tier"))
            .and_then(Json::as_str),
        Some("require_approval_external_publish")
    );
    registry.shutdown();
}

#[test]
fn external_publish_tier_denied_never_calls_the_server() {
    let (_dir, _app_data, log, store, gate, registry) = policy_env("mcp-tier-deny");
    start_run(&store, "run-deny", "publish again");
    let denier = spawn_approver(Arc::clone(&gate), "deny", &log, 0);
    let denied = publish_call(&store, &gate, &registry, "run-deny");
    let _ = denier.join().expect("denier");
    assert!(!denied.executed);
    assert_eq!(
        stored_call_count(&log),
        0,
        "denied publish never called the server"
    );
    registry.shutdown();
}
