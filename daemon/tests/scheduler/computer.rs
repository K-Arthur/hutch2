//! Computer use routes for the person's screens (Figma AG, AH): what this
//! computer has for browser use, each assistant's computer access, its
//! browser profile, the browsers open now, and a run's browser steps.

use hutch_daemon::json::Json;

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
