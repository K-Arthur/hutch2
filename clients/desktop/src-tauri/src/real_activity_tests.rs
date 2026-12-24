use serde_json::json;

use super::*;
use crate::daemon_mock as mock;

#[test]
fn activity_says_so_when_the_run_list_cannot_be_read() {
    let dir = mock::scratch("activity-runs-fail");
    let problem = json!({"code": "internal_error", "message": "transcript store is locked"});
    let (client, _server) =
        mock::serve_by_path(vec![("/v1/runs?limit=100", 503, problem.to_string())], 1);
    let error = list_activity(Some(&client), &dir).expect_err("an unreadable run list is an error");
    assert!(error.contains("run list could not be read"), "{error}");
    assert!(error.contains("transcript store is locked"), "{error}");
}

#[test]
fn activity_says_so_when_the_run_list_is_the_wrong_shape() {
    let dir = mock::scratch("activity-runs-shape");
    let (client, _server) = mock::serve_by_path(
        vec![("/v1/runs?limit=100", 200, r#"{"runs": []}"#.to_string())],
        1,
    );
    let error = list_activity(Some(&client), &dir).expect_err("wrong shape is an error");
    assert!(error.contains("not understand"), "{error}");
}

#[test]
fn activity_with_no_runs_is_an_empty_page_not_an_error() {
    let dir = mock::scratch("activity-empty");
    let (client, _server) = mock::serve_by_path(
        vec![
            ("/v1/runs?limit=100", 200, "[]".to_string()),
            ("/v1/bots", 200, "[]".to_string()),
            (
                "/v1/brief",
                404,
                r#"{"code":"not_found","message":"no brief"}"#.to_string(),
            ),
        ],
        6,
    );
    let view = list_activity(Some(&client), &dir).expect("an empty day is fine");
    assert_eq!(view["groups"], json!([]));
}
