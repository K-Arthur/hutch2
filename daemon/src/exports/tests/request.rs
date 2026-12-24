use crate::json::{self, Json};

use super::super::{ExportFormat, parse_query_request, parse_request};

fn parse(text: &str) -> Result<super::super::ExportRequest, super::super::ExportError> {
    let body = json::parse(text).expect("valid json fixture");
    parse_request(&body)
}

fn error_code(text: &str) -> &'static str {
    parse(text).expect_err("must reject").code
}

#[test]
fn valid_request_parses_and_unknown_fields_are_rejected() {
    let request =
        parse(r#"{"format":"json","run_ids":["run-1","run.2:x_y"],"allow_live_private":true}"#)
            .expect("valid");
    assert_eq!(request.format, ExportFormat::Json);
    assert_eq!(request.run_ids, vec!["run-1", "run.2:x_y"]);
    assert!(request.allow_live_private);
    assert_eq!(request.session.title, "Untitled session");
    let with_session = parse(
        r#"{"format":"markdown","run_ids":["run-1"],"session":{"id":"local-2","title":"Desk notes","kind":"job","assistant_id":"alpha","assistant_name":"Alpha"}}"#,
    )
    .expect("valid session");
    assert_eq!(with_session.session.id, "local-2");
    assert_eq!(with_session.session.kind, "job");
    assert_eq!(with_session.session.assistant_name, "Alpha");
    assert_eq!(
        error_code(r#"{"format":"json","run_ids":["run-1"],"extra":1}"#),
        "invalid_request"
    );
    assert_eq!(
        error_code(r#"{"format":"json","run_ids":["run-1"],"allow_live_private":"yes"}"#),
        "invalid_request"
    );
}

#[test]
fn format_and_run_id_validation_errors_are_stable() {
    assert_eq!(error_code(r#"[]"#), "invalid_request");
    assert_eq!(error_code(r#"{"run_ids":["run-1"]}"#), "invalid_format");
    assert_eq!(
        error_code(r#"{"format":"pdf","run_ids":["run-1"]}"#),
        "invalid_format"
    );
    assert_eq!(error_code(r#"{"format":"json"}"#), "run_ids_required");
    assert_eq!(
        error_code(r#"{"format":"json","run_ids":[]}"#),
        "run_ids_required"
    );
    assert_eq!(
        error_code(r#"{"format":"json","run_ids":["run 1"]}"#),
        "invalid_run_id"
    );
    assert_eq!(
        error_code(r#"{"format":"json","run_ids":[7]}"#),
        "invalid_run_id"
    );
    assert_eq!(
        error_code(r#"{"format":"json","run_ids":["run-1","run-1"]}"#),
        "invalid_run_id"
    );
    let long = "a".repeat(129);
    let long_json = format!(r#"{{"format":"json","run_ids":["{long}"]}}"#);
    assert_eq!(error_code(&long_json), "invalid_run_id");
    let many: Vec<String> = (0..201).map(|index| format!("\"run-{index}\"")).collect();
    let many_json = format!(r#"{{"format":"json","run_ids":[{}]}}"#, many.join(","));
    assert_eq!(error_code(&many_json), "too_many_runs");
}

#[test]
fn session_validation_bounds_strings_controls_and_kind() {
    assert_eq!(
        error_code(r#"{"format":"json","run_ids":["run-1"],"session":"chat"}"#),
        "invalid_session"
    );
    assert_eq!(
        error_code(r#"{"format":"json","run_ids":["run-1"],"session":{"kind":"unknown"}}"#),
        "invalid_session"
    );
    assert_eq!(
        error_code(r#"{"format":"json","run_ids":["run-1"],"session":{"title":"bad\nline"}}"#),
        "invalid_session"
    );
    assert_eq!(
        error_code(r#"{"format":"json","run_ids":["run-1"],"session":{"title":42}}"#),
        "invalid_session"
    );
    assert_eq!(
        error_code(r#"{"format":"json","run_ids":["run-1"],"session":{"nope":"x"}}"#),
        "invalid_session"
    );
    let long_title = "t".repeat(513);
    let body =
        format!(r#"{{"format":"json","run_ids":["run-1"],"session":{{"title":"{long_title}"}}}}"#);
    assert_eq!(error_code(&body), "invalid_session");
}

#[test]
fn query_route_defaults_to_markdown_and_validates_inputs() {
    let request = parse_query_request(None, "run-1").expect("default");
    assert_eq!(request.format, ExportFormat::Markdown);
    assert_eq!(request.run_ids, vec!["run-1"]);
    let json_request = parse_query_request(Some("json"), "run-1").expect("json");
    assert_eq!(json_request.format, ExportFormat::Json);
    assert!(parse_query_request(Some("pdf"), "run-1").is_err());
    assert!(parse_query_request(None, "bad id").is_err());
    let body = Json::string("x");
    assert!(parse_request(&body).is_err());
}
