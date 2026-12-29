use std::path::PathBuf;

use super::*;
use crate::bots::config::{BotConfig, MemoryConfig, save};

fn temp_app_data(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "hutch-agents-{name}-{}-{}",
        std::process::id(),
        crate::time::unix_millis()
    ));
    std::fs::create_dir_all(&dir).expect("dir");
    dir
}

fn agent(app_data: &Path, id: &str, schedule: Schedule, shared: &[&str]) {
    let workspace = app_data.join("ws").join(id);
    std::fs::create_dir_all(&workspace).expect("workspace");
    save(
        app_data,
        &BotConfig {
            id: id.to_string(),
            name: format!("Agent {id}"),
            face: "robot".to_string(),
            job_description: format!("{id} work"),
            persona: format!("I am {id}."),
            tools: vec!["file_read".to_string()],
            workspace: workspace.to_string_lossy().into_owned(),
            schedule,
            triggers: Vec::new(),
            memory: MemoryConfig {
                shared_with: shared.iter().map(|id| id.to_string()).collect(),
            },
            origin: Origin::user(),
            delegates: Vec::new(),
            allowed_domains: Vec::new(),
        },
    )
    .expect("save");
}

use crate::bots::config::Schedule;

#[test]
fn list_puts_the_main_agent_first_and_reports_state_and_origin() {
    let app_data = temp_app_data("list");
    agent(&app_data, "mail", Schedule::Manual, &[]);
    let views = list(&app_data, None, None).expect("list");
    let ids: Vec<&str> = views
        .iter()
        .filter_map(|v| v.get("id").and_then(Json::as_str))
        .collect();
    assert_eq!(ids, vec!["default", "mail"]);
    let mail = &views[1];
    assert_eq!(mail.get("state").and_then(Json::as_str), Some("active"));
    assert_eq!(
        mail.get("origin")
            .and_then(|o| o.get("kind"))
            .and_then(Json::as_str),
        Some("user")
    );
}

#[test]
fn clone_copies_the_spec_but_not_memory_grants_or_workspace() {
    let app_data = temp_app_data("clone");
    agent(&app_data, "other", Schedule::Manual, &[]);
    agent(&app_data, "mail", Schedule::Manual, &["other"]);
    std::fs::create_dir_all(app_data.join("memory/bots")).expect("memory dir");
    std::fs::write(
        crate::bots::memory::bot_memory_path(&app_data, "mail"),
        "secret notes",
    )
    .expect("memory");
    let body = crate::json::parse(r#"{"id":"mail-two"}"#).expect("body");
    let view = clone_from_json(&app_data, "mail", &body).expect("clone");
    assert_eq!(
        view.get("name").and_then(Json::as_str),
        Some("Agent mail copy")
    );
    assert_eq!(
        view.get("persona").and_then(Json::as_str),
        Some("I am mail.")
    );
    let shared = view
        .get("memory")
        .and_then(|m| m.get("shared_with"))
        .and_then(Json::as_array);
    assert_eq!(shared.map(<[Json]>::len), Some(0));
    let origin = view.get("origin").expect("origin");
    assert_eq!(origin.get("kind").and_then(Json::as_str), Some("clone"));
    assert_eq!(origin.get("source").and_then(Json::as_str), Some("mail"));
    let workspace = view
        .get("workspace")
        .and_then(Json::as_str)
        .expect("workspace");
    assert!(
        workspace.ends_with("agent-workspaces/mail-two"),
        "{workspace}"
    );
    assert!(Path::new(workspace).is_dir());
    assert!(!crate::bots::memory::bot_memory_path(&app_data, "mail-two").exists());
    assert_eq!(view.get("paused").and_then(Json::as_bool), Some(false));
}

#[test]
fn a_scheduled_clone_starts_paused_and_ids_cannot_collide() {
    let app_data = temp_app_data("clone-paused");
    let cron = Schedule::Cron {
        expression: "0 9 * * *".to_string(),
        timezone: "UTC".to_string(),
    };
    agent(&app_data, "brief", cron, &[]);
    let body = crate::json::parse(r#"{"id":"brief-two","name":"Brief two"}"#).expect("body");
    let view = clone_from_json(&app_data, "brief", &body).expect("clone");
    assert_eq!(view.get("paused").and_then(Json::as_bool), Some(true));
    let again = clone_from_json(&app_data, "brief", &body).expect_err("exists");
    assert_eq!(again.code, "bot_exists");
    let missing = crate::json::parse(r#"{"id":"x"}"#).expect("body");
    assert_eq!(
        clone_from_json(&app_data, "nobody", &missing)
            .expect_err("unknown")
            .code,
        "unknown_bot"
    );
}

#[test]
fn archiving_filters_the_list_and_the_main_agent_is_refused() {
    let app_data = temp_app_data("archive");
    agent(&app_data, "mail", Schedule::Manual, &[]);
    agent(&app_data, "default", Schedule::Manual, &[]);
    set_state(&app_data, "mail", AgentState::Archived).expect("archive");
    let active = list(&app_data, None, Some(AgentState::Active)).expect("active");
    assert_eq!(active.len(), 1);
    let archived = list(&app_data, None, Some(AgentState::Archived)).expect("archived");
    assert_eq!(archived[0].get("id").and_then(Json::as_str), Some("mail"));
    assert!(
        archived[0]
            .get("archived_at")
            .and_then(Json::as_str)
            .is_some()
    );
    let error = set_state(&app_data, "default", AgentState::Archived).expect_err("main");
    assert_eq!(error.code, "main_agent_not_archivable");
    assert_eq!(
        set_state(&app_data, "ghost", AgentState::Archived)
            .expect_err("ghost")
            .code,
        "unknown_bot"
    );
}

#[test]
fn templates_are_the_ready_made_catalog() {
    let app_data = temp_app_data("templates");
    let Json::Array(items) = templates(&app_data) else {
        panic!("templates must be an array");
    };
    assert!(!items.is_empty());
    for item in items {
        assert_eq!(item.get("kind").and_then(Json::as_str), Some("ready_made"));
        assert!(item.get("version").and_then(Json::as_str).is_some());
    }
}
