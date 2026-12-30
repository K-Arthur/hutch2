//! Browser session controls without a browser: C1 1.20.0 routes answer
//! `no_browser` and never create one.

use hutch_daemon::json::Json;

use crate::harness::{Harness, manual_schedule, response_json};
use crate::routines::QUIET_ACP;

fn setup(name: &str) -> Harness {
    let harness = Harness::new(name, QUIET_ACP, 60);
    harness.write_bot("alpha", manual_schedule(), vec![], "alpha browses");
    harness
}

fn text<'a>(value: &'a Json, key: &str) -> &'a str {
    value.get(key).and_then(Json::as_str).unwrap_or("")
}

#[test]
fn session_controls_without_a_browser_answer_no_browser() {
    let harness = setup("computer-session-controls");
    for action in ["takeover", "handback", "pause", "resume"] {
        let (status, body) =
            harness.post(&format!("/v1/computer/sessions/alpha/{action}"), None, "");
        assert_eq!(status, 404, "{action}: {body}");
        assert_eq!(text(&response_json(&body), "code"), "no_browser", "{body}");
    }
    let (status, body) = harness.post(
        "/v1/computer/sessions/alpha/input",
        None,
        r#"{"type":"input_insert_text","text":"x"}"#,
    );
    assert_eq!(status, 404, "{body}");
    let (status, _) = harness.post("/v1/computer/sessions/alpha/input", None, "not json");
    assert_eq!(status, 400);
    let (status, _) = harness.get("/v1/computer/sessions/alpha/live");
    assert_eq!(status, 404);
    let (status, _) = harness.post("/v1/computer/sessions/..%2Fx/takeover", None, "");
    assert_eq!(status, 400);
}
