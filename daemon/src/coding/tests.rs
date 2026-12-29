use super::CreateSessionRequest;
use super::caps::SessionOptions;
use super::engine::{EngineId, ModelSource};
use super::selections;
use crate::json::{self, Json};

fn temp_dir(name: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "hutch-coding-unit-{name}-{}-{}",
        std::process::id(),
        crate::time::unix_millis()
    ));
    std::fs::create_dir_all(&path).expect("temp dir");
    path
}

#[test]
fn create_session_request_rejects_unknown_fields_and_requires_ids() {
    let good = Json::object(vec![
        ("engine", Json::string("opencode")),
        ("workspace_id", Json::string("ws-1")),
        ("mode", Json::string("plan")),
    ]);
    let parsed = CreateSessionRequest::parse(&good).expect("parse");
    assert_eq!(parsed.engine, "opencode");
    assert_eq!(parsed.mode.as_deref(), Some("plan"));
    let unknown = Json::object(vec![
        ("engine", Json::string("opencode")),
        ("workspace_id", Json::string("ws-1")),
        ("bypass_permissions", Json::from(true)),
    ]);
    assert!(CreateSessionRequest::parse(&unknown).is_err());
    let missing = Json::object(vec![("engine", Json::string("opencode"))]);
    assert!(CreateSessionRequest::parse(&missing).is_err());
}

#[test]
fn modes_are_limited_to_plan_and_build() {
    assert_eq!(
        selections::normalize_mode(EngineId::OpenCode, None).expect("build"),
        "build"
    );
    assert_eq!(
        selections::normalize_mode(EngineId::CommandCode, Some("plan")).expect("plan"),
        "plan"
    );
    assert!(selections::normalize_mode(EngineId::CommandCode, Some("bypass")).is_err());
    assert!(selections::normalize_mode(EngineId::CommandCode, Some("dont-ask")).is_err());
}

#[test]
fn stored_session_options_roundtrip_keeps_modes_and_current_values() {
    let normalized = Json::object(vec![
        (
            "modes",
            Json::Array(vec![Json::object(vec![
                ("id", Json::string("plan")),
                ("name", Json::string("Plan")),
                ("description", Json::string("read only")),
            ])]),
        ),
        ("current_mode", Json::string("plan")),
        (
            "config_options",
            Json::Array(vec![Json::object(vec![
                ("id", Json::string("model")),
                ("current_value", Json::string("m1")),
                (
                    "options",
                    Json::Array(vec![Json::object(vec![
                        ("value", Json::string("m1")),
                        ("name", Json::string("Model 1")),
                    ])]),
                ),
            ])]),
        ),
    ]);
    let options = SessionOptions::from_stored(&normalized);
    assert_eq!(options.current_mode.as_deref(), Some("plan"));
    assert_eq!(options.mode_values(), vec!["plan".to_string()]);
    assert_eq!(
        options
            .option("model")
            .map(|item| item.current_value.as_str()),
        Some("m1")
    );
    let again = options.to_json();
    assert_eq!(
        again.get("current_mode").and_then(Json::as_str),
        Some("plan")
    );
}

#[test]
fn model_source_parsing_accepts_only_known_sources() {
    assert_eq!(
        ModelSource::parse("hutch_router"),
        Some(ModelSource::HutchRouter)
    );
    assert_eq!(
        ModelSource::parse("engine_native"),
        Some(ModelSource::EngineNative)
    );
    assert_eq!(ModelSource::parse("bypass"), None);
}

#[test]
fn workspace_allowlist_writes_entries_and_preserves_existing_policy() {
    let app_data = temp_dir("policy");
    std::fs::create_dir_all(app_data.join("policy")).expect("policy dir");
    let existing = Json::object(vec![
        ("policy_version", Json::string("1.1.0")),
        ("workspace", Json::string("/old/workspace")),
        ("note", Json::string("keep")),
        (
            "allowlists",
            Json::object(vec![(
                "paths",
                Json::Array(vec![Json::object(vec![
                    ("id", Json::string("docs")),
                    ("value", Json::string("/docs")),
                ])]),
            )]),
        ),
    ]);
    std::fs::write(app_data.join("policy/policy.json"), existing.to_string()).expect("policy");
    let workspace = temp_dir("ws");
    let canonical = std::fs::canonicalize(&workspace).expect("canonical");
    super::policy_allowlist::ensure_workspace_entries(&app_data, "ws-1", &canonical)
        .expect("entries");
    let text = std::fs::read_to_string(app_data.join("policy/policy.json")).expect("read");
    let policy = json::parse(&text).expect("json");
    assert_eq!(policy.get("note").and_then(Json::as_str), Some("keep"));
    let paths = policy
        .get("allowlists")
        .and_then(|item| item.get("paths"))
        .and_then(Json::as_array)
        .expect("paths");
    assert!(
        paths
            .iter()
            .any(|item| item.get("id").and_then(Json::as_str) == Some("coding:ws-1"))
    );
    let commands = policy
        .get("allowlists")
        .and_then(|item| item.get("commands"))
        .and_then(Json::as_array)
        .expect("commands");
    let rm = commands
        .iter()
        .find(|item| item.get("value").and_then(Json::as_str) == Some("rm"))
        .expect("rm command");
    assert_eq!(rm.get("auto_allow").and_then(Json::as_bool), Some(false));
    assert!(commands.iter().any(|item| {
        item.get("value").and_then(Json::as_str) == Some("cargo")
            && item.get("auto_allow").and_then(Json::as_bool) == Some(false)
    }));
    let _ = std::fs::remove_dir_all(&app_data);
    let _ = std::fs::remove_dir_all(&workspace);
}

#[test]
fn workspace_path_validation_rejects_relative_missing_and_files() {
    assert!(super::workspace_validate::validate_workspace("relative/path").is_err());
    assert!(super::workspace_validate::validate_workspace("/definitely/missing/hutch").is_err());
    let dir = temp_dir("validate");
    let file = dir.join("file.txt");
    std::fs::write(&file, b"x").expect("file");
    assert!(super::workspace_validate::validate_workspace(file.to_str().expect("utf8")).is_err());
    let canonical = std::fs::canonicalize(&dir).expect("canonical");
    assert_eq!(
        super::workspace_validate::validate_workspace(dir.to_str().expect("utf8")).expect("dir"),
        canonical
    );
    let _ = std::fs::remove_dir_all(&dir);
}
