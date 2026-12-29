#[path = "agents_routes_support/mod.rs"]
mod agents_routes_support;
#[path = "support/mod.rs"]
mod support;

use hutch_daemon::json::{self, Json};

use agents_routes_support::{Harness, agent_body, raw_call};

#[test]
fn agents_routes_create_clone_list_and_template_with_bots_deprecated() {
    let h = Harness::new("agents-routes");
    let workspace = h.app_data().join("mail-ws");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let (status, _, created) = h.call(
        "POST",
        "/v1/agents",
        Some("create-mail-1"),
        &agent_body("mail", &workspace),
    );
    assert_eq!(status, 201, "{created}");
    assert_eq!(created.get("state").and_then(Json::as_str), Some("active"));
    let (status, _, replay) = h.call(
        "POST",
        "/v1/agents",
        Some("create-mail-1"),
        &agent_body("mail", &workspace),
    );
    assert_eq!(
        (status, replay.get("id").and_then(Json::as_str)),
        (200, Some("mail"))
    );
    let (status, _, clone) = h.call(
        "POST",
        "/v1/agents/mail/clone",
        Some("clone-mail-1"),
        r#"{"id":"mail-two"}"#,
    );
    assert_eq!(status, 201, "{clone}");
    assert_eq!(
        clone
            .get("origin")
            .and_then(|o| o.get("source"))
            .and_then(Json::as_str),
        Some("mail")
    );
    let (_, _, list) = h.call("GET", "/v1/agents", None, "");
    let ids: Vec<&str> = list
        .as_array()
        .expect("list")
        .iter()
        .filter_map(|v| v.get("id").and_then(Json::as_str))
        .collect();
    assert_eq!(ids, vec!["default", "mail", "mail-two"]);
    assert_agent_records(&h);
    let (status, _, templates) = h.call("GET", "/v1/agent-templates", None, "");
    assert_eq!(status, 200);
    assert!(templates.as_array().is_some_and(|items| !items.is_empty()));
    let (status, head, _) = h.call("GET", "/v1/bots", None, "");
    assert_eq!(status, 200);
    assert!(head.contains("Deprecation: true"), "{head}");
    assert!(head.contains("rel=\"successor-version\""), "{head}");
    let (status, _, refused) = h.call(
        "PATCH",
        "/v1/agents/default",
        Some("archive-main-1"),
        r#"{"state":"archived"}"#,
    );
    assert_eq!(status, 409, "{refused}");
}

#[test]
fn a_new_agent_runs_as_its_own_zeroclaw_agent_with_its_own_token() {
    let h = Harness::new("agents-own-session");
    let workspace = h.app_data().join("mail-ws");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let (status, _, _) = h.call(
        "POST",
        "/v1/agents",
        Some("create-mail-2"),
        &agent_body("mail", &workspace),
    );
    assert_eq!(status, 201);
    let (status, run) = h.run("mail", "hello", "run-mail-0001");
    assert_eq!(status, 201, "{run}");
    let run_id = run
        .get("id")
        .and_then(Json::as_str)
        .expect("run id")
        .to_string();
    h.wait_run(&run_id, "completed");
    let opened = h.wait_log("new", "mail");
    let canonical = std::fs::canonicalize(&workspace).expect("canonical");
    assert_eq!(opened.get("cwd").and_then(Json::as_str), canonical.to_str());
    let prompt = h.wait_log("prompt", "mail");
    assert_ne!(
        prompt.get("proxy").and_then(Json::as_u64),
        Some(401),
        "the agent's token must be accepted"
    );
    let config =
        std::fs::read_to_string(h.app_data().join("zeroclaw/config.toml")).expect("config");
    assert!(config.contains("[agents.mail]"));
    assert!(config.contains("workspace_only = true"));
    assert!(
        !config.contains("api_key"),
        "tokens must never reach config.toml"
    );
    let (status, _, _) = raw_call(
        h.port_proxy(&h.app_data()),
        "POST",
        "/v1/chat/completions",
        None,
        "",
        "{}",
    );
    assert_eq!(
        status, 401,
        "an unauthenticated local caller must be refused"
    );
    let (status, _, _) = raw_call(
        h.port_proxy(&h.app_data()),
        "POST",
        "/v1/chat/completions",
        Some("forged-token"),
        "",
        "{}",
    );
    assert_eq!(status, 401);
}

#[test]
fn archiving_a_busy_agent_stops_its_model_calls_and_refuses_new_runs() {
    let h = Harness::new("agents-archive");
    let workspace = h.app_data().join("mail-ws");
    std::fs::create_dir_all(&workspace).expect("workspace");
    h.call(
        "POST",
        "/v1/agents",
        Some("create-mail-3"),
        &agent_body("mail", &workspace),
    );
    let (status, run) = h.run("mail", "HOLD", "run-mail-hold1");
    assert_eq!(status, 201, "{run}");
    let run_id = run
        .get("id")
        .and_then(Json::as_str)
        .expect("run id")
        .to_string();
    h.wait_log("held", "mail");
    let (status, _, archived) = h.call(
        "PATCH",
        "/v1/agents/mail",
        Some("archive-mail-1"),
        r#"{"state":"archived"}"#,
    );
    assert_eq!(status, 200, "{archived}");
    assert_eq!(
        archived.get("state").and_then(Json::as_str),
        Some("archived")
    );
    let after = h.wait_log("after_cancel", "mail");
    assert_eq!(
        after.get("proxy").and_then(Json::as_u64),
        Some(401),
        "a retired agent's token must be refused"
    );
    h.wait_run(&run_id, "cancelled");
    let (status, refused) = h.run("mail", "hello", "run-mail-0002");
    assert_eq!(status, 409, "{refused}");
    assert_eq!(
        refused.get("code").and_then(Json::as_str),
        Some("agent_archived")
    );
    assert_restore_issues_a_fresh_token(&h);
}

/// Archiving keeps the agent's files; restoring it reloads the engine, so its
/// next run's model calls carry a fresh, accepted token.
fn assert_restore_issues_a_fresh_token(h: &Harness) {
    let memory_dir = h.app_data().join("bots/mail.json");
    assert!(memory_dir.exists(), "archiving keeps the agent's files");
    let (status, _, restored) = h.call(
        "PATCH",
        "/v1/agents/mail",
        Some("restore-mail-1"),
        r#"{"state":"active"}"#,
    );
    assert_eq!(
        (status, restored.get("state").and_then(Json::as_str)),
        (200, Some("active"))
    );
    let (status, run) = h.run("mail", "hello", "run-mail-0003");
    assert_eq!(status, 201, "{run}");
    let run_id = run
        .get("id")
        .and_then(Json::as_str)
        .expect("run id")
        .to_string();
    h.wait_run(&run_id, "completed");
    let calls: Vec<Json> = h
        .log()
        .into_iter()
        .filter(|e| e.get("event").and_then(Json::as_str) == Some("prompt"))
        .collect();
    assert_ne!(
        calls
            .last()
            .and_then(|e| e.get("proxy"))
            .and_then(Json::as_u64),
        Some(401),
        "a restored agent gets a fresh token"
    );
}

fn assert_agent_records(h: &Harness) {
    let records =
        std::fs::read_to_string(h.app_data().join("transcript/events.jsonl")).expect("transcript");
    let agent_records: Vec<(String, String)> = records
        .lines()
        .filter_map(|line| json::parse(line).ok())
        .filter_map(|record| {
            let kind = record.get("type").and_then(Json::as_str)?.to_string();
            let id = record
                .get("payload")?
                .get("agent_id")?
                .as_str()?
                .to_string();
            kind.starts_with("agent.").then_some((kind, id))
        })
        .collect();
    assert_eq!(
        agent_records,
        vec![
            ("agent.created".to_string(), "mail".to_string()),
            ("agent.cloned".to_string(), "mail-two".to_string()),
        ]
    );
}

#[test]
fn concurrent_creates_with_one_idempotency_key_make_one_agent() {
    let h = Harness::new("agents-concurrent-key");
    let workspace = h.app_data().join("once-ws");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let body = agent_body("once", &workspace);
    let port = h.port;
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
    let mut handles = Vec::new();
    for _ in 0..8 {
        let barrier = std::sync::Arc::clone(&barrier);
        let body = body.clone();
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            agents_routes_support::raw_call(
                port,
                "POST",
                "/v1/agents",
                Some(agents_routes_support::TOKEN),
                "Idempotency-Key: concurrent-agent-0001\r\n",
                &body,
            )
        }));
    }
    let mut ids = Vec::new();
    for handle in handles {
        let (status, _head, text_body) = handle.join().expect("thread");
        assert!(status == 200 || status == 201, "{status} {text_body}");
        let value = json::parse(&text_body).expect("json");
        ids.push(
            value
                .get("id")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string(),
        );
    }
    ids.sort();
    ids.dedup();
    assert_eq!(ids, vec!["once".to_string()]);
    let (_, _, list) = h.call("GET", "/v1/agents", None, "");
    let once = list
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter(|item| item.get("id").and_then(Json::as_str) == Some("once"))
                .count()
        })
        .unwrap_or(0);
    assert_eq!(once, 1, "{list}");
}
