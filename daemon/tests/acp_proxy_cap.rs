#[path = "support/mod.rs"]
mod harness_support;
#[path = "provider_support/mod.rs"]
mod provider_support;
#[path = "acp_proxy_support/mod.rs"]
mod proxy_support;

use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::policy::{GateOutcome, PolicyGate, bridge};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::paths;

use proxy_support::*;

#[test]
fn unpriceable_proxied_call_records_unknown_never_zero() {
    let ghost = costing_server(None, "Ghost");
    let provider = proxied_provider(ghost.url(), vec![cached_model("vendor/cheap")]);
    let router = sticky_router("openrouter", "bot-a", "vendor/cheap");
    let harness = Harness::new(
        "proxy-unknown",
        provider,
        router,
        &proxy_request("vendor/cheap"),
    );
    let detail = harness.run("unknown cost task", "bot-a");
    let cost = payload(&detail, "budget.tick").get("cost").expect("cost");
    assert_eq!(
        cost.get("pricing_available").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(cost.get("computed_usd"), Some(&Json::Null));
    assert_eq!(cost.get("unit_prices"), Some(&Json::Null));
    assert_eq!(
        cost.get("unpriced_tokens").and_then(Json::as_u64),
        Some(1010)
    );
    let cache = payload(&detail, "cache.measurement");
    assert_eq!(
        cache.get("cache_read_state").and_then(Json::as_str),
        Some("unavailable")
    );
    assert_eq!(cache.get("cache_read_tokens"), Some(&Json::Null));
    assert_eq!(cache.get("cache_rate_per_token"), Some(&Json::Null));
}

#[test]
fn cap_below_proxied_run_cost_denies_like_a_router_run() {
    let priced = costing_server(Some(0), "Relace");
    let provider = proxied_provider(priced.url(), vec![cached_model("vendor/cheap")]);
    let router = sticky_router("openrouter", "bot-a", "vendor/cheap");
    let harness = Harness::new(
        "proxy-cap",
        provider,
        router,
        &proxy_request("vendor/cheap"),
    );
    let detail = harness.run("priced task", "bot-a");
    let computed = payload(&detail, "budget.tick")
        .get("cost")
        .and_then(|cost| cost.get("computed_usd"))
        .and_then(Json::as_f64)
        .expect("computed");
    assert!(computed > 0.0);
    let workspace = harness.app_data.join("workspace");
    write_policy_file(
        &harness.app_data,
        &workspace,
        r#"{"per_run_usd": 0.000001}"#,
    );
    let store = Arc::new(Store::open(paths::transcript_path(&harness.app_data)).expect("store"));
    let gate = PolicyGate::open(&harness.app_data, store).expect("gate");
    let params = permission(&workspace);
    let parsed = bridge::parse_permission(&params).expect("permission");
    let outcome = gate
        .evaluate(&parsed, &detail.run.run_id, "2026-12-15T12:00:00Z")
        .expect("evaluate");
    let GateOutcome::Immediate(decision) = outcome else {
        panic!("over-cap proxied action must deny")
    };
    assert_eq!(decision.decision.as_str(), "deny");
    assert_eq!(decision.reason_code.as_str(), "denied_cap_exceeded");
    assert_eq!(decision.matched_rule.id.as_deref(), Some("per_run_usd"));
}

fn write_policy_file(app_data: &std::path::Path, workspace: &std::path::Path, caps: &str) {
    let policy = format!(
        r#"{{
          "policy_version": "1.1.0",
          "workspace": "{}",
          "park_ttl_seconds": 60,
          "barred_classes": ["sign"],
          "allowlists": {{
            "paths": [{{"id": "ws", "value": "{}", "auto_allow": false}}]
          }},
          "caps": {caps},
          "profile_by_bot": {{}}
        }}"#,
        workspace.display(),
        workspace.display()
    );
    std::fs::write(app_data.join("policy/policy.json"), policy).expect("policy");
}

fn permission(workspace: &std::path::Path) -> Json {
    let summary = format!("path: {}/notes.txt", workspace.display());
    Json::object(vec![
        ("sessionId", Json::string("proxy-session")),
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
                (
                    "rawInput",
                    Json::object(vec![("tool", Json::string("write_file"))]),
                ),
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
