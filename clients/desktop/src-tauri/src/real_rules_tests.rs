use serde_json::json;

use super::*;
use crate::daemon_mock as mock;

#[test]
fn the_skill_list_says_so_when_the_engine_is_not_connected() {
    let error = list_skills(None, &mock::scratch("skills-offline")).expect_err("offline");
    assert!(error.contains("not connected"), "{error}");
}

#[test]
fn the_skill_list_reports_a_daemon_error_instead_of_an_empty_catalog() {
    let problem = json!({"code": "internal_error", "message": "skill store is locked"});
    let (client, _server) = mock::serve_by_path(vec![("/v1/skills", 503, problem.to_string())], 1);
    let error = list_skills(Some(&client), &mock::scratch("skills-fail")).expect_err("must fail");
    assert!(error.contains("skill store is locked"), "{error}");
}

#[test]
fn the_skill_list_rejects_a_reply_that_is_not_a_list() {
    let (client, _server) = mock::serve_by_path(vec![("/v1/skills", 200, "{}".to_string())], 1);
    let error = list_skills(Some(&client), &mock::scratch("skills-shape")).expect_err("shape");
    assert!(error.contains("shape"), "{error}");
}

#[test]
fn no_skills_installed_is_a_normal_empty_catalog() {
    let (client, _server) = mock::serve_by_path(vec![("/v1/skills", 200, "[]".to_string())], 1);
    let view = list_skills(Some(&client), &mock::scratch("skills-none")).expect("empty is fine");
    assert_eq!(view["skills"], json!([]));
}
