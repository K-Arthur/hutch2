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

#[test]
#[ignore = "needs HUTCH_ZEROCLAW_BIN: run with --ignored"]
fn a_conversation_follow_up_reaches_the_model_with_its_history_after_a_restart() {
    use hutch_daemon::json::Json;
    let mut h = RealHarness::new("zc-real-conversation");
    h.create_agent("alpha");
    let (status, created) = h.call(
        "POST",
        "/v1/conversations",
        Some("create-conv-real-1"),
        r#"{"kind":"dm","agent_id":"alpha","title":"Counting"}"#,
    );
    assert_eq!(status, 201, "{created}");
    let id = created
        .get("id")
        .and_then(Json::as_str)
        .expect("id")
        .to_string();
    h.post_message(&id, "post-real-count-1", "COUNT");
    assert_eq!(h.agent_replies(&id, 1), vec!["USER_TURNS 1"]);
    h.post_message(&id, "post-real-count-2", "COUNT");
    assert_eq!(
        h.agent_replies(&id, 2),
        vec!["USER_TURNS 1", "USER_TURNS 2"]
    );
    h.restart();
    h.post_message(&id, "post-real-count-3", "COUNT");
    assert_eq!(
        h.agent_replies(&id, 3),
        vec!["USER_TURNS 1", "USER_TURNS 2", "USER_TURNS 3"],
        "the reopened session carried both earlier turns to the model"
    );
    let transcript =
        std::fs::read_to_string(h.app_data.join("transcript/events.jsonl")).expect("transcript");
    assert_eq!(transcript.matches("\"session.reopened\"").count(), 1);
    assert_eq!(transcript.matches("\"type\":\"run.ended\"").count(), 3);
}

#[test]
#[ignore = "needs HUTCH_ZEROCLAW_BIN: run with --ignored"]
fn a_group_lead_hands_off_by_mention_to_another_agents_own_session() {
    use hutch_daemon::json::Json;
    let h = RealHarness::new("zc-real-group");
    h.create_agent("alpha");
    h.create_agent("beta");
    let (status, created) = h.call(
        "POST",
        "/v1/conversations",
        Some("create-group-real-1"),
        r#"{"kind":"group","lead_agent_id":"alpha","member_ids":["beta"],"title":"Pair"}"#,
    );
    assert_eq!(status, 201, "{created}");
    let id = created
        .get("id")
        .and_then(Json::as_str)
        .expect("id")
        .to_string();
    h.post_message(&id, "post-group-real-1", "RELAY beta");
    let replies = h.agent_replies(&id, 2);
    assert_eq!(replies[0], "PASSING TO @beta", "the lead answered first");
    assert!(
        replies[1].starts_with("ACK Agent alpha: PASSING TO @beta"),
        "beta answered the lead's message in its own turn: {replies:?}"
    );
    let transcript =
        std::fs::read_to_string(h.app_data.join("transcript/events.jsonl")).expect("transcript");
    assert_eq!(
        transcript.matches("\"type\":\"session.opened\"").count(),
        2,
        "each agent opened its own engine session"
    );
    for agent in ["alpha", "beta"] {
        assert!(
            transcript.contains(&format!("\"bot_id\":\"{agent}\"")),
            "a run for {agent}"
        );
    }
    assert!(
        transcript.contains(&format!("\"ref\":\"conversation:{id}:")),
        "group runs carry the person's message as their origin"
    );
}

#[test]
#[ignore = "needs HUTCH_ZEROCLAW_BIN: run with --ignored"]
fn a_handoff_job_reaches_the_model_with_only_its_declared_item() {
    use hutch_daemon::json::Json;
    let h = RealHarness::new("zc-real-handoff");
    h.create_agent("alpha");
    h.create_agent("beta");
    let (_, created) = h.call(
        "POST",
        "/v1/conversations",
        Some("create-handoff-real-1"),
        r#"{"kind":"dm","agent_id":"alpha","title":"Source"}"#,
    );
    let id = created
        .get("id")
        .and_then(Json::as_str)
        .expect("id")
        .to_string();
    h.post_message(&id, "post-handoff-real-1", "carry this line please");
    h.agent_replies(&id, 1);
    h.post_message(&id, "post-handoff-real-2", "private aside never sent");
    h.agent_replies(&id, 2);
    let (_, page) = h.call(
        "GET",
        &format!("/v1/conversations/{id}/messages?limit=10"),
        None,
        "",
    );
    let first = page
        .get("items")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .and_then(|item| item.get("id"))
        .and_then(Json::as_str)
        .expect("first message")
        .to_string();
    let body =
        format!(r#"{{"agent_id":"beta","task":"Summarise the item","item_ids":["{first}"]}}"#);
    let (status, handed) = h.call(
        "POST",
        &format!("/v1/conversations/{id}/handoff"),
        Some("handoff-real-0001"),
        &body,
    );
    assert_eq!(status, 202, "{handed}");
    let job = handed
        .get("conversation")
        .and_then(|job| job.get("id"))
        .and_then(Json::as_str)
        .expect("job")
        .to_string();
    let replies = h.agent_replies(&job, 1);
    assert!(
        replies[0].contains("carry this line please"),
        "the declared item reached beta's model call: {replies:?}"
    );
    let calls = h.model.calls();
    let last = calls.last().expect("a model call");
    let seen = last.get("last_user").and_then(Json::as_str).unwrap_or("");
    assert!(!seen.contains("private aside"), "{seen}");
}
