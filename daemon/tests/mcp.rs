#[path = "provider_support/mod.rs"]
mod support;

#[path = "mcp_support/mod.rs"]
mod ms;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hutch_daemon::json::Json;
use hutch_daemon::mcp;
use hutch_daemon::policy::{Approval, ApprovalState, PolicyGate};

use ms::*;

#[test]
fn offered_tools_enforce_allowlist_and_bot_scope_and_children_exit() {
    let env = Env::new("s110-mcp-offer", "{}", true, true);
    let offered = mcp::offered_tools(&env.app_data, &env.store, "fixture", Some("alpha"))
        .expect("offered alpha");
    let names: Vec<&str> = offered.iter().map(|tool| tool.name.as_str()).collect();
    assert_eq!(names, vec!["lookup", "update"]);
    assert_eq!(offered[0].canonical_name, "mcp.fixture.lookup");
    let records = env.store.records().expect("records");
    let refusal = records
        .iter()
        .find(|record| {
            record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
                && record.get("source").and_then(Json::as_str) == Some("hutch:mcp")
                && record
                    .get("raw")
                    .and_then(|raw| raw.get("tool"))
                    .and_then(Json::as_str)
                    == Some("forbidden")
        })
        .expect("forbidden refusal recorded");
    assert_eq!(
        refusal.get("session_id").and_then(Json::as_str),
        Some("mcp-server:fixture")
    );
    let beta = mcp::offered_tools(&env.app_data, &env.store, "fixture", Some("beta"))
        .expect("offered beta");
    assert!(beta.is_empty(), "beta has no MCP tools in its tool set");
    let log = env.log_text();
    let started = log
        .lines()
        .filter_map(|line| line.strip_prefix("started "))
        .next_back()
        .expect("fixture started");
    let pid: u32 = started.parse().expect("pid");
    assert!(
        !Path::new(&format!("/proc/{pid}")).exists(),
        "MCP fixture process {pid} survived close"
    );
}

fn assert_task_detail(detail: &hutch_daemon::store::RunDetail) {
    let proposed = event(detail, "tool.proposed");
    assert_eq!(
        proposed
            .get("payload")
            .and_then(|value| value.get("tool_name"))
            .and_then(Json::as_str),
        Some("mcp.fixture.lookup")
    );
    let decision = event(detail, "policy.decision");
    assert_eq!(
        decision
            .get("payload")
            .and_then(|value| value.get("decision"))
            .and_then(|value| value.get("decision"))
            .and_then(Json::as_str),
        Some("allow")
    );
    let executed = event(detail, "tool.executed");
    let receipt = executed
        .get("payload")
        .and_then(|value| value.get("receipt"))
        .expect("receipt");
    assert_eq!(
        receipt.get("target").and_then(Json::as_str),
        Some("mcp:fixture:lookup")
    );
    assert_eq!(
        receipt.get("outcome").and_then(Json::as_str),
        Some("executed")
    );
    assert_eq!(detail.tool_calls.len(), 1);
    let tick = event(detail, "budget.tick");
    let cost = tick
        .get("payload")
        .and_then(|value| value.get("cost"))
        .expect("cost");
    assert_eq!(
        cost.get("model").and_then(Json::as_str),
        Some("mcp.fixture.lookup")
    );
    assert_eq!(cost.get("computed_usd").and_then(Json::as_f64), Some(0.002));
    assert_eq!(
        cost.get("pricing_available").and_then(Json::as_bool),
        Some(true)
    );
}

#[test]
fn mcp_tool_completes_real_task_with_policy_receipt_and_cost() {
    let env = Env::new("s110-mcp-task", "{}", true, true);
    env.start_run("run-mcp-task", "alpha", "look up key alpha");
    let result = mcp::call_tool(
        &env.app_data,
        Arc::clone(&env.store),
        Arc::clone(&env.gate),
        "run-mcp-task",
        "fixture",
        "lookup",
        Json::object(vec![("key", Json::string("alpha"))]),
    )
    .expect("mcp call");
    assert!(result.executed, "{:?}", result.output);
    assert_eq!(result.output.as_deref(), Some("value:alpha"));
    let detail = env.store.run("run-mcp-task").expect("detail").expect("run");
    assert_task_detail(&detail);
    assert!(env.log_text().contains("call lookup"));
}

#[test]
fn forbidden_tool_is_refused_and_recorded() {
    let env = Env::new("s110-mcp-forbidden", "{}", true, true);
    env.start_run("run-mcp-alpha", "alpha", "try forbidden");
    let err = mcp::call_tool(
        &env.app_data,
        Arc::clone(&env.store),
        Arc::clone(&env.gate),
        "run-mcp-alpha",
        "fixture",
        "forbidden",
        Json::object(vec![]),
    )
    .expect_err("outside allowlist");
    assert!(err.contains("outside the per-server allowlist"), "{err}");
    let records = env.store.records().expect("records");
    let refused = records
        .iter()
        .find(|record| {
            record.get("run_id").and_then(Json::as_str) == Some("run-mcp-alpha")
                && record.get("source").and_then(Json::as_str) == Some("hutch:mcp")
                && record
                    .get("raw")
                    .and_then(|raw| raw.get("tool"))
                    .and_then(Json::as_str)
                    == Some("forbidden")
        })
        .expect("allowlist refusal recorded on the run");
    assert_eq!(
        refused.get("record_kind").and_then(Json::as_str),
        Some("unmapped")
    );
    assert!(!env.log_text().contains("call forbidden"));
}

#[test]
fn bot_without_tool_is_denied_and_not_called() {
    let env = Env::new("s110-mcp-beta", "{}", true, true);
    env.start_run("run-mcp-beta", "beta", "look up");
    let before = env.log_text().matches("call lookup").count();
    let denied = mcp::call_tool(
        &env.app_data,
        Arc::clone(&env.store),
        Arc::clone(&env.gate),
        "run-mcp-beta",
        "fixture",
        "lookup",
        Json::object(vec![("key", Json::string("beta"))]),
    )
    .expect("checked call");
    assert!(!denied.executed);
    assert_eq!(denied.reason_code.as_str(), "denied_permission_tier");
    let detail = env.store.run("run-mcp-beta").expect("detail").expect("run");
    let decision = event(&detail, "policy.decision");
    assert_eq!(
        decision
            .get("payload")
            .and_then(|value| value.get("decision"))
            .and_then(|value| value.get("matched_rule"))
            .and_then(|value| value.get("id"))
            .and_then(Json::as_str),
        Some("bot-tools:beta")
    );
    assert_eq!(env.log_text().matches("call lookup").count(), before);
    assert!(
        !detail
            .events
            .iter()
            .any(|event| event.get("type").and_then(Json::as_str) == Some("tool.executed"))
    );
}

fn spawn_approver(gate: Arc<PolicyGate>) -> std::thread::JoinHandle<Approval> {
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            let pending = gate
                .approvals(Some(ApprovalState::Pending))
                .unwrap_or_default();
            if let Some(approval) = pending
                .iter()
                .find(|approval| approval.action_tool == "mcp.fixture.update")
            {
                return gate
                    .decide(&approval.id, "approve_once", "test-approver")
                    .expect("decide");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("approval for mcp.fixture.update never parked");
    })
}

fn assert_unknown_cost_detail(detail: &hutch_daemon::store::RunDetail, approval_id: &str) {
    let requested = event(detail, "approval.requested");
    assert_eq!(
        requested
            .get("payload")
            .and_then(|value| value.get("policy_reason"))
            .and_then(Json::as_str),
        Some("park_cost_unknown")
    );
    let executed = event(detail, "tool.executed");
    let receipt = executed
        .get("payload")
        .and_then(|value| value.get("receipt"))
        .expect("receipt");
    assert_eq!(
        receipt.get("approval_id").and_then(Json::as_str),
        Some(approval_id)
    );
    let tick = event(detail, "budget.tick");
    let cost = tick
        .get("payload")
        .and_then(|value| value.get("cost"))
        .expect("cost");
    assert_eq!(
        cost.get("model").and_then(Json::as_str),
        Some("mcp.fixture.update")
    );
    assert_eq!(
        cost.get("pricing_available").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(cost.get("computed_usd"), Some(&Json::Null));
}

#[test]
fn unknown_mcp_cost_parks_under_caps_and_approval_executes() {
    let env = Env::new("s110-mcp-unknown", r#"{"per_run_usd":0.5}"#, false, false);
    env.start_run("run-mcp-update", "alpha", "update notes");
    let approver = spawn_approver(Arc::clone(&env.gate));
    let result = mcp::call_tool(
        &env.app_data,
        Arc::clone(&env.store),
        Arc::clone(&env.gate),
        "run-mcp-update",
        "fixture",
        "update",
        Json::object(vec![("path", Json::string("notes.txt"))]),
    )
    .expect("approved call");
    let approval = approver.join().expect("approver");
    assert!(result.executed);
    assert_eq!(result.approval_id.as_deref(), Some(approval.id.as_str()));
    let detail = env
        .store
        .run("run-mcp-update")
        .expect("detail")
        .expect("run");
    assert_unknown_cost_detail(&detail, &approval.id);
    assert!(env.log_text().contains("call update"));
}
