//! Computer use routes for the person's screens (Figma AG, AH): what this
//! computer has for browser use, each assistant's computer access, its
//! browser profile, the browsers open now, and a run's browser steps.

use hutch_daemon::json::Json;
use hutch_daemon::store::payload::{ApprovalRequested, Money as PayloadMoney, approval_requested};
use hutch_daemon::store::{EventType, RecordDraft, Source};

use crate::harness::{Harness, manual_schedule, response_json};
use crate::routines::QUIET_ACP;

fn setup(name: &str) -> Harness {
    let harness = Harness::new(name, QUIET_ACP, 60);
    harness.write_bot("alpha", manual_schedule(), vec![], "alpha browses");
    harness
}

fn rows_of(body: &Json) -> Vec<Json> {
    body.get("rows")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default()
}

fn row<'a>(rows: &'a [Json], id: &str) -> &'a Json {
    rows.iter()
        .find(|row| row.get("id").and_then(Json::as_str) == Some(id))
        .unwrap_or_else(|| panic!("no row {id} in {rows:?}"))
}

fn text<'a>(value: &'a Json, key: &str) -> &'a str {
    value.get(key).and_then(Json::as_str).unwrap_or("")
}

#[test]
fn diagnostics_say_what_browser_use_needs_on_this_computer() {
    let harness = setup("computer-diagnostics");
    let (status, body) = harness.get("/v1/computer/diagnostics");
    assert_eq!(status, 200, "{body}");
    let rows = rows_of(&response_json(&body));
    let helper = row(&rows, "browser_helper");
    assert_eq!(text(helper, "state"), "needs", "{helper}");
    assert!(
        text(helper, "detail").contains("hutch-daemon computer install"),
        "{helper}"
    );
    assert_eq!(text(row(&rows, "chrome"), "state"), "needs");
    assert_eq!(text(row(&rows, "desktop"), "state"), "unavailable");
    assert_eq!(text(row(&rows, "this_computer"), "state"), "ok");

    let (status, body) = harness.post("/v1/computer/diagnostics/refresh", None, "");
    assert_eq!(status, 200, "{body}");
    assert_eq!(rows_of(&response_json(&body)).len(), rows.len());
}

#[test]
fn an_assistants_computer_access_is_its_browser_tools() {
    let harness = setup("computer-access");
    let (status, body) = harness.get("/v1/agents/alpha/computer");
    assert_eq!(status, 200, "{body}");
    let access = response_json(&body);
    assert_eq!(
        access.get("browser").and_then(Json::as_bool),
        Some(false),
        "{access}"
    );
    assert_eq!(access.get("desktop").and_then(Json::as_bool), Some(false));
    assert_eq!(access.get("level").and_then(Json::as_u64), Some(0));
    assert_eq!(
        access
            .get("profile")
            .and_then(|p| p.get("exists"))
            .and_then(Json::as_bool),
        Some(false)
    );

    let (status, body) = harness.send(
        "PUT",
        "/v1/agents/alpha/computer",
        Some("computer-on-0001"),
        r#"{"browser":true}"#,
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        response_json(&body).get("browser").and_then(Json::as_bool),
        Some(true)
    );
    let (_, agent) = harness.get("/v1/agents/alpha");
    let agent = response_json(&agent);
    let tools: Vec<&str> = agent
        .get("tools")
        .and_then(Json::as_array)
        .map(|tools| tools.iter().filter_map(Json::as_str).collect())
        .unwrap_or_default();
    assert!(tools.contains(&"shell"), "other tools stay: {tools:?}");
    assert!(tools.contains(&"hutch.computer_open"), "{tools:?}");
    assert!(tools.contains(&"hutch.computer_snapshot"), "{tools:?}");

    let (status, body) = harness.send(
        "PUT",
        "/v1/agents/alpha/computer",
        Some("computer-off-0001"),
        r#"{"browser":false}"#,
    );
    assert_eq!(status, 200, "{body}");
    let (_, agent) = harness.get("/v1/agents/alpha");
    assert!(!agent.contains("hutch.computer_"), "{agent}");
    assert!(agent.contains("\"shell\""), "{agent}");
}

#[test]
fn desktop_control_is_refused_in_this_version() {
    let harness = setup("computer-desktop");
    let (_, body) = harness.get("/v1/agents/alpha/computer");
    let access = response_json(&body);
    assert_eq!(
        access.get("policy_unavailable"),
        Some(&Json::Null),
        "{access}"
    );
    assert!(
        access
            .get("allowed_sites")
            .and_then(Json::as_array)
            .is_some()
    );
    let (status, _) = harness.get("/v1/agents/nobody/computer");
    assert_eq!(status, 404);
    let (status, body) = harness.send(
        "PUT",
        "/v1/agents/alpha/computer",
        Some("computer-desk-0001"),
        r#"{"desktop":true}"#,
    );
    assert_eq!(status, 422, "{body}");
    assert_eq!(text(&response_json(&body), "code"), "desktop_not_available");
    let (status, _) = harness.send(
        "PUT",
        "/v1/agents/alpha/computer",
        Some("computer-odd-0001"),
        r#"{"level":2}"#,
    );
    assert_eq!(status, 400, "unknown fields are refused");
    let (status, body) = harness.send(
        "PUT",
        "/v1/agents/alpha/computer",
        None,
        r#"{"browser":true}"#,
    );
    assert_eq!(status, 400, "a change needs an Idempotency-Key: {body}");
}

#[test]
fn malformed_computer_access_changes_are_refused() {
    let harness = setup("computer-malformed");
    for (key, body, wanted) in [
        ("computer-bad-browser", r#"{"browser":"yes"}"#, 422),
        (
            "computer-bad-desktop",
            r#"{"browser":true,"desktop":"no"}"#,
            400,
        ),
        ("computer-no-browser", r#"{}"#, 422),
    ] {
        let (status, reply) = harness.send("PUT", "/v1/agents/alpha/computer", Some(key), body);
        assert_eq!(status, wanted, "{body}: {reply}");
    }
    let (_, agent) = harness.get("/v1/agents/alpha");
    assert!(!agent.contains("hutch.computer_"), "{agent}");
}

#[test]
fn clearing_a_profile_deletes_its_folder_once() {
    let harness = setup("computer-profile");
    let profile = harness
        .app_data()
        .join("computer")
        .join("profiles")
        .join("alpha");
    std::fs::create_dir_all(&profile).expect("profile dir");
    std::fs::write(profile.join("Cookies"), "secret cookie").expect("cookie");
    let (_, body) = harness.get("/v1/agents/alpha/computer");
    let access = response_json(&body);
    assert_eq!(
        access
            .get("profile")
            .and_then(|p| p.get("exists"))
            .and_then(Json::as_bool),
        Some(true)
    );
    assert!(
        access
            .get("profile")
            .and_then(|p| p.get("bytes"))
            .and_then(Json::as_u64)
            .unwrap_or(0)
            > 0
    );

    let (status, body) = harness.post("/v1/agents/alpha/computer/profile/clear", None, "{}");
    assert_eq!(status, 400, "{body}");
    let (status, body) = harness.post(
        "/v1/agents/alpha/computer/profile/clear",
        Some("clear-profile-0001"),
        "{}",
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        response_json(&body).get("cleared").and_then(Json::as_bool),
        Some(true)
    );
    assert!(!profile.exists());
    let (status, body) = harness.post(
        "/v1/agents/alpha/computer/profile/clear",
        Some("clear-profile-0002"),
        "{}",
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        response_json(&body).get("cleared").and_then(Json::as_bool),
        Some(false)
    );
}

#[test]
fn no_browsers_are_open_and_stopping_none_says_so() {
    let harness = setup("computer-sessions");
    let (status, body) = harness.get("/v1/computer/sessions");
    assert_eq!(status, 200, "{body}");
    assert_eq!(response_json(&body), Json::Array(Vec::new()));
    let (status, body) = harness.post("/v1/computer/sessions/alpha/stop", None, "");
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        response_json(&body).get("stopped").and_then(Json::as_bool),
        Some(false)
    );
    let (status, _) = harness.post("/v1/computer/sessions/..%2Fx/stop", None, "");
    assert_eq!(status, 400);
}

#[test]
fn a_run_that_is_not_there_has_no_screen() {
    let harness = setup("computer-screen");
    let (status, _) = harness.get("/v1/runs/run-nope/screen");
    assert_eq!(status, 404);
}

fn computer_payload(png: &[u8]) -> Json {
    Json::object(vec![
        (
            "sentence",
            Json::string("Click \u{201c}Add to cart\u{201d} on shop.example.com"),
        ),
        ("class", Json::string("network")),
        ("actor", Json::string("Research")),
        ("intent", Json::string("check the oak desk")),
        (
            "target",
            Json::object(vec![
                ("role", Json::string("button")),
                ("name", Json::string("Add to cart")),
                ("url", Json::string("https://shop.example.com/item/42")),
            ]),
        ),
        ("box", Json::Null),
        (
            "screenshot",
            Json::object(vec![
                ("artifact_id", Json::string("shot-1-1")),
                (
                    "sha256",
                    Json::string(hutch_daemon::sha256::sha256_hex(png)),
                ),
                ("bytes", Json::from(png.len() as u64)),
                ("width", Json::from(1280u64)),
                ("height", Json::from(720u64)),
                ("mime", Json::string("image/png")),
                ("expires_at", Json::string("2099-01-04T12:00:00Z")),
                ("redacted", Json::from(true)),
            ]),
        ),
    ])
}

fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&[8, 2, 0, 0, 0]);
    bytes
}

fn start_picture_run(store: &hutch_daemon::store::Store) {
    let run = hutch_daemon::store::RunStart {
        run_id: "run-picture".to_string(),
        session_id: Some("sess-picture".to_string()),
        prompt: "check the oak desk".to_string(),
        bot_id: "alpha".to_string(),
        backend: "zeroclaw".to_string(),
        provider: "provider".to_string(),
        model: "model".to_string(),
        routing_chain: Vec::new(),
        routing_index: 0,
        turn: 1,
        occurred_at: "2026-12-28T12:00:00Z".to_string(),
    };
    store.start_run(run).expect("run");
}

fn append_picture_approval(store: &hutch_daemon::store::Store, computer: &Json) {
    let payload = approval_requested(&ApprovalRequested {
        approval_id: "hutch-approval-shot",
        source_approval_id: "bridge-1",
        correlated_tool_call_id: Some("bridge-1"),
        action_class: "network",
        action_tool: "hutch.computer_click",
        target_kind: "url",
        target_value: "https://shop.example.com/item/42",
        kind: Some("computer"),
        computer: Some(computer),
        command: None,
        summary: "click button \"Add to cart\"",
        summary_truncated: false,
        cost_so_far: PayloadMoney::unknown(),
        options: vec!["approve_once", "allow_run", "deny"],
        expires_at: "2026-12-28T12:05:00Z",
        policy_reason: Some("park_new_consequential_action"),
        decision_id: Some("decision-shot"),
        requested_at: Some("2026-12-28T12:00:00Z"),
    });
    store
        .append(RecordDraft::new(
            EventType::ApprovalRequested,
            "run-picture",
            "2026-12-28T12:00:00Z",
            Source::hutch("policy"),
            payload,
        ))
        .expect("approval record");
}

fn seed_picture_approval(harness: &Harness) -> Vec<u8> {
    let store = harness.open_store();
    start_picture_run(&store);
    let root = harness.app_data().join("computer").join("screenshots");
    std::fs::create_dir_all(&root).expect("screenshot dir");
    let png = png_bytes(1280, 720);
    std::fs::write(root.join("shot-1-1.png"), &png).expect("picture");
    let computer = computer_payload(&png);
    append_picture_approval(&store, &computer);
    png
}
#[test]
fn a_computer_approval_and_its_screenshot_are_served_and_expire() {
    let harness = setup("computer-picture");
    let png = seed_picture_approval(&harness);
    let (status, body) = harness.get("/v1/approvals/hutch-approval-shot");
    assert_eq!(status, 200, "{body}");
    let approval = response_json(&body);
    assert_eq!(
        approval.get("kind").and_then(Json::as_str),
        Some("computer")
    );
    let options = approval
        .get("options")
        .and_then(Json::as_array)
        .expect("options");
    assert!(options.iter().any(|o| {
        o.get("decision").and_then(Json::as_str) == Some("allow_run")
            && o.get("label").and_then(Json::as_str) == Some("Allow on this site for this run")
    }));
    assert_eq!(
        approval
            .get("computer")
            .and_then(|c| c.get("target"))
            .and_then(|t| t.get("name"))
            .and_then(Json::as_str),
        Some("Add to cart")
    );
    let (status, content_type, bytes) =
        harness.get_raw("/v1/approvals/hutch-approval-shot/screenshot");
    assert_eq!(status, 200, "{content_type}");
    assert!(content_type.starts_with("image/png"), "{content_type}");
    assert_eq!(bytes, png);
    let (status, body) = harness.get("/v1/approvals/no-such-approval/screenshot");
    assert_eq!(status, 404, "{body}");
    let (status, body) = harness.get("/v1/computer/grants");
    assert_eq!(status, 200, "{body}");
    assert_eq!(response_json(&body), Json::Array(Vec::new()));
    let (status, body) = harness.post("/v1/computer/grants/run-picture/end", None, "{}");
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        response_json(&body).get("ended").and_then(Json::as_bool),
        Some(false)
    );
    let (status, _) = harness.post("/v1/computer/grants/../end", None, "{}");
    assert_eq!(status, 400);
}
