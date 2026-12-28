//! The approval gap, checked on the real pinned ZeroClaw (run with --ignored).
//!
//! Spike S-CU1 from the computer use assessment, kept as a regression test:
//! a session must offer the model no ZeroClaw scheduler, browser or
//! screenshot tool, and a `web_fetch` call must come to Hutch's gate instead
//! of running on ZeroClaw's own default approval.
#[path = "provider_support/mod.rs"]
mod provider_support;
#[path = "support/mod.rs"]
mod support;
#[path = "zeroclaw_real_support/mod.rs"]
mod zeroclaw_real_support;

use std::time::{Duration, Instant};

use hutch_daemon::json::Json;
use zeroclaw_real_support::RealHarness;

/// ZeroClaw's eleven core tools, which `[tools] optional = []` keeps, and
/// `ask_user`, which carries ZeroClaw's approval requests to Hutch.
const CORE: &[&str] = &[
    "ask_user",
    "shell",
    "file_read",
    "file_write",
    "file_edit",
    "glob_search",
    "content_search",
    "memory_recall",
    "memory_store",
    "memory_forget",
    "web_fetch",
    "git_operations",
];

fn offered_names(call: &Json) -> Vec<String> {
    call.get("tool_names")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Json::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[test]
#[ignore = "needs HUTCH_ZEROCLAW_BIN: run with --ignored"]
fn a_session_offers_only_core_tools_and_no_zeroclaw_scheduler_or_browser() {
    let h = RealHarness::new("zc-gate-offered");
    h.create_agent("alpha");
    let run = h.start_run("alpha", "COUNT", "run-gate-offered");
    assert_eq!(h.wait_terminal(&run), "completed");
    let calls = h.model.calls();
    let first = calls.first().expect("the model was called");
    let names = offered_names(first);
    assert!(!names.is_empty(), "no tool list reached the model: {first}");
    for name in &names {
        assert!(
            CORE.contains(&name.as_str()),
            "ZeroClaw offered {name}, which Hutch does not list: {names:?}"
        );
    }
    for name in ["shell", "file_read", "web_fetch"] {
        assert!(
            names.contains(&name.to_string()),
            "{name} missing: {names:?}"
        );
    }
}

#[test]
#[ignore = "needs HUTCH_ZEROCLAW_BIN: run with --ignored"]
fn a_web_fetch_outside_the_agents_tools_is_refused_by_hutchs_gate() {
    let h = RealHarness::new("zc-gate-fetch-refused");
    h.create_agent("alpha");
    let run = h.start_run(
        "alpha",
        "FETCH https://example.invalid/gate-check",
        "run-gate-fetch-refused",
    );
    assert_eq!(h.wait_terminal(&run), "completed");
    let decision = gate_decision(&h, &run, "web_fetch");
    assert_eq!(
        decision.get("decision").and_then(Json::as_str),
        Some("deny"),
        "{decision}"
    );
    let text = h.agent_text(&run);
    assert!(
        text.contains("Denied by user"),
        "ZeroClaw refused on its own instead of asking Hutch: {text}"
    );
}

#[test]
#[ignore = "needs HUTCH_ZEROCLAW_BIN: run with --ignored"]
fn a_web_fetch_the_agent_may_use_parks_for_the_person_and_a_denial_stops_it() {
    let h = RealHarness::new("zc-gate-fetch-parked");
    let workspace = h.create_agent_with_tools("fetcher", &["file_read", "web_fetch"]);
    allow_host_with_approval(&h, &workspace, "example.invalid");
    let run = h.start_run(
        "fetcher",
        "FETCH https://example.invalid/gate-check",
        "run-gate-fetch-parked",
    );
    let approval = wait_for_pending(&h, &run);
    assert!(
        approval.to_string().contains("web_fetch"),
        "the parked call is not the fetch: {approval}"
    );
    let id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let (status, decided) = h.call(
        "POST",
        &format!("/v1/approvals/{id}/decision"),
        Some("gate-fetch-deny"),
        r#"{"decision":"deny"}"#,
    );
    assert_eq!(status, 200, "{decided}");
    assert_eq!(h.wait_terminal(&run), "completed");
    let text = h.agent_text(&run);
    assert!(text.contains("Denied by user"), "{text}");
}

/// A policy document that lists `host` as a domain the person approves each
/// time, so a fetch there parks instead of failing closed.
fn allow_host_with_approval(h: &RealHarness, workspace: &std::path::Path, host: &str) {
    let dir = h.app_data.join("policy");
    std::fs::create_dir_all(&dir).expect("policy dir");
    let document = format!(
        r#"{{"policy_version":"1.1.0","workspace":"{}","park_ttl_seconds":60,"barred_classes":["sign"],"allowlists":{{"paths":[],"commands":[],"domains":[{{"id":"gate-check","value":"{host}","private":false,"include_subdomains":false,"auto_allow":false}}]}},"caps":{{}},"profile_by_bot":{{}}}}"#,
        workspace.display()
    );
    std::fs::write(dir.join("policy.json"), document).expect("policy");
}

/// The gate's decision for the run's first call of `tool`.
fn gate_decision(h: &RealHarness, run: &str, tool: &str) -> Json {
    let (_, detail) = h.call("GET", &format!("/v1/runs/{run}/transcript"), None, "");
    let events = detail
        .get("events")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    events
        .iter()
        .filter(|event| event.get("type").and_then(Json::as_str) == Some("policy.decision"))
        .filter_map(|event| {
            event
                .get("payload")
                .and_then(|p| p.get("decision"))
                .cloned()
        })
        .find(|decision| decision.to_string().contains(tool))
        .unwrap_or_else(|| panic!("Hutch's gate never decided {tool}: {detail}\n{}", logs(h)))
}

/// The run's pending approval, or a panic naming what the run did instead:
/// a fetch that ZeroClaw approved on its own never parks.
fn wait_for_pending(h: &RealHarness, run: &str) -> Json {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let (_, approvals) = h.call("GET", "/v1/approvals", None, "");
        let found = approvals.as_array().and_then(|items| {
            items
                .iter()
                .find(|item| {
                    item.get("state").and_then(Json::as_str) == Some("pending")
                        && item.to_string().contains(run)
                })
                .cloned()
        });
        if let Some(approval) = found {
            return approval;
        }
        let (_, detail) = h.call("GET", &format!("/v1/runs/{run}"), None, "");
        let state = detail.get("state").and_then(Json::as_str).unwrap_or("");
        assert!(
            !matches!(state, "completed" | "failed" | "cancelled"),
            "the run ended without asking Hutch: {}\n{}",
            h.agent_text(run),
            logs(h)
        );
        assert!(
            Instant::now() < deadline,
            "no approval for {run}: {approvals}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn logs(h: &RealHarness) -> String {
    let mut out = String::new();
    for entry in std::fs::read_dir(h.app_data.join("logs"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
        let tail: Vec<&str> = text.lines().rev().take(40).collect();
        out.push_str(&format!("== {}\n", entry.path().display()));
        for line in tail.into_iter().rev() {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}
