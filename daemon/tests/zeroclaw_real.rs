//! End-to-end checks against the real pinned ZeroClaw (run with --ignored).
#[path = "provider_support/mod.rs"]
mod provider_support;
#[path = "support/mod.rs"]
mod support;
#[path = "zeroclaw_real_support/mod.rs"]
mod zeroclaw_real_support;

use zeroclaw_real_support::RealHarness;

#[test]
#[ignore = "needs HUTCH_ZEROCLAW_BIN: run with --ignored"]
fn each_agent_is_its_own_zeroclaw_agent_jailed_to_its_workspace() {
    let h = RealHarness::new("zc-real-agents");
    let alpha = h.create_agent("alpha");
    let beta = h.create_agent("beta-two");
    let own = h.start_run(
        "alpha",
        &format!("READ {}", alpha.join("secret.txt").display()),
        "run-alpha-own",
    );
    assert_eq!(h.wait_terminal(&own), "completed");
    assert!(
        h.agent_text(&own).contains("secret of alpha"),
        "{}",
        h.agent_text(&own)
    );
    let other = h.start_run(
        "alpha",
        &format!("READ {}", beta.join("secret.txt").display()),
        "run-alpha-other",
    );
    assert_eq!(h.wait_terminal(&other), "completed");
    let text = h.agent_text(&other);
    assert!(
        !text.contains("secret of beta-two"),
        "alpha read beta's file: {text}"
    );
    assert!(text.contains("TOOL_RESULT error"), "{text}");
    let theirs = h.start_run(
        "beta-two",
        &format!("READ {}", beta.join("secret.txt").display()),
        "run-beta-own",
    );
    assert_eq!(h.wait_terminal(&theirs), "completed");
    assert!(h.agent_text(&theirs).contains("secret of beta-two"));
    let config = std::fs::read_to_string(h.app_data.join("zeroclaw/config.toml")).expect("config");
    assert!(config.contains("[agents.alpha]") && config.contains("[agents.beta-two]"));
    assert!(
        !config.contains("api_key"),
        "tokens must stay out of config.toml"
    );
    assert!(
        !h.model.calls().is_empty(),
        "the model was never called through the proxy"
    );
}

#[test]
#[ignore = "needs HUTCH_ZEROCLAW_BIN: run with --ignored"]
fn archiving_a_running_agent_cancels_its_turn() {
    let h = RealHarness::new("zc-real-archive");
    h.create_agent("alpha");
    let run = h.start_run("alpha", "SLOW 80", "run-alpha-slow");
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let (status, view) = h.call(
        "PATCH",
        "/v1/agents/alpha",
        Some("archive-alpha-key"),
        r#"{"state":"archived"}"#,
    );
    assert_eq!(status, 200, "{view}");
    assert_eq!(h.wait_terminal(&run), "cancelled");
    let body = r#"{"prompt":"hello","bot_id":"alpha"}"#;
    let (status, refused) = h.call("POST", "/v1/runs", Some("run-alpha-after"), body);
    assert_eq!(status, 409, "{refused}");
}
