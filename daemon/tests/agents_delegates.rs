//! `delegates` on `/v1/agents`: the list is checked when it is saved, shown in
//! the agent view, rendered into the engine config, and left off a clone.

#[path = "agents_routes_support/mod.rs"]
mod agents_routes_support;
#[path = "support/mod.rs"]
mod support;

use hutch_daemon::json::Json;

use agents_routes_support::{Harness, agent_body};

fn create(h: &Harness, id: &str, tools: &str) {
    let workspace = h.app_data().join(format!("{id}-ws"));
    std::fs::create_dir_all(&workspace).expect("workspace");
    let body = agent_body(id, &workspace).replace(r#""tools":["file_read"]"#, tools);
    let (status, _, created) = h.call("POST", "/v1/agents", Some(&format!("create-{id}-1")), &body);
    assert_eq!(status, 201, "{created}");
}

fn code(value: &Json) -> &str {
    value.get("code").and_then(Json::as_str).unwrap_or("")
}

#[test]
fn delegates_are_checked_shown_and_not_cloned() {
    let h = Harness::new("agents-delegates");
    create(&h, "lead", r#""tools":["file_read","shell"]"#);
    create(&h, "reader", r#""tools":["file_read"]"#);
    create(&h, "writer", r#""tools":["file_read","file_write"]"#);
    let patch = |key: &str, body: &str| h.call("PATCH", "/v1/agents/lead", Some(key), body);
    let (status, _, missing) = patch("del-missing-1", r#"{"delegates":["nobody"]}"#);
    assert_eq!((status, code(&missing)), (400, "unknown_delegate"));
    let (status, _, wider) = patch("del-wider-01", r#"{"delegates":["writer"]}"#);
    assert_eq!((status, code(&wider)), (409, "delegate_wider"));
    let (status, _, itself) = patch("del-self-001", r#"{"delegates":["lead"]}"#);
    assert_eq!(status, 400, "{itself}");
    let (status, _, view) = patch("del-ok-00001", r#"{"delegates":["reader"]}"#);
    assert_eq!(status, 200, "{view}");
    let (_, _, shown) = h.call("GET", "/v1/agents/lead", None, "");
    assert_eq!(
        shown
            .get("delegates")
            .and_then(Json::as_array)
            .map(|items| items.len()),
        Some(1),
        "{shown}"
    );
    let (status, _, clone) = h.call(
        "POST",
        "/v1/agents/lead/clone",
        Some("clone-lead-1"),
        r#"{"id":"lead-two"}"#,
    );
    assert_eq!(status, 201, "{clone}");
    assert_eq!(
        clone
            .get("delegates")
            .and_then(Json::as_array)
            .map(|items| items.len()),
        Some(0),
        "a clone starts with no delegates"
    );
}

fn render(h: &Harness) -> String {
    hutch_daemon::provider::zeroclaw::render_for_engine(
        &h.app_data(),
        "http://127.0.0.1:1/v1",
        None,
    )
    .expect("render")
    .text
}

#[test]
fn the_engine_config_grants_delegation_only_to_listed_active_agents() {
    let h = Harness::new("agents-delegates-render");
    create(&h, "lead", r#""tools":["file_read","shell"]"#);
    create(&h, "reader", r#""tools":["file_read"]"#);
    let (status, _, view) = h.call(
        "PATCH",
        "/v1/agents/lead",
        Some("del-ok-00002"),
        r#"{"delegates":["reader"]}"#,
    );
    assert_eq!(status, 200, "{view}");
    let rendered = render(&h);
    assert!(
        rendered.contains(r#"delegates = [{ agent = "reader", mode = "bounded" }]"#),
        "{rendered}"
    );
    assert_eq!(rendered.matches("mode = \"allow\"").count(), 1);
    assert!(rendered.contains("max_delegation_depth = 2"));
    let (status, _, archived) = h.call(
        "PATCH",
        "/v1/agents/reader",
        Some("archive-reader-1"),
        r#"{"state":"archived"}"#,
    );
    assert_eq!(status, 200, "{archived}");
    assert!(
        !render(&h).contains("agent = \"reader\""),
        "an archived delegate is left out of the engine config"
    );
}

#[test]
fn changing_delegates_reloads_the_engine_config_before_the_next_run() {
    let h = Harness::new("agents-delegates-reload");
    create(&h, "lead", r#""tools":["file_read","shell"]"#);
    create(&h, "reader", r#""tools":["file_read"]"#);
    let (status, first) = h.run("lead", "hello", "run-reload-1");
    assert_eq!(status, 201, "{first}");
    h.wait_run(
        first.get("id").and_then(Json::as_str).expect("run id"),
        "completed",
    );
    let config_path = h.app_data().join("zeroclaw/config.toml");
    let before = std::fs::read_to_string(&config_path).expect("config");
    assert!(!before.contains("agent = \"reader\""), "{before}");
    let (status, _, patched) = h.call(
        "PATCH",
        "/v1/agents/lead",
        Some("del-reload-01"),
        r#"{"delegates":["reader"]}"#,
    );
    assert_eq!(status, 200, "{patched}");
    let (status, second) = h.run("lead", "hello again", "run-reload-2");
    assert_eq!(status, 201, "{second}");
    h.wait_run(
        second.get("id").and_then(Json::as_str).expect("run id"),
        "completed",
    );
    let after = std::fs::read_to_string(&config_path).expect("config");
    assert!(
        after.contains(r#"delegates = [{ agent = "reader", mode = "bounded" }]"#),
        "{after}"
    );
}
