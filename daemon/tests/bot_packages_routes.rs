//! `/v1/bot-packages` end to end through the channel: one profile exports two
//! agents and a group preset, a clean profile reviews and installs the file,
//! a tampered copy is refused, and removing takes the agents out of service.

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

const EXPORT: &str = r#"{"id":"desk","name":"Research desk","version":"1.0.0","agent_ids":["lead","helper"],"entry":{"kind":"group","title":"Research","lead":"lead","members":["helper"],"mention_rule":"lead","opening_message":"Ask the desk anything."}}"#;

fn exported() -> (Harness, Json, String) {
    let source = Harness::with_file_secrets("pkg-source");
    create(&source, "lead", r#""tools":["file_read","shell"]"#);
    create(&source, "helper", r#""tools":["file_read"]"#);
    let (status, _, _) = source.call(
        "PATCH",
        "/v1/agents/lead",
        Some("link-lead-01"),
        r#"{"delegates":["helper"]}"#,
    );
    assert_eq!(status, 200);
    let (status, _, out) = source.call(
        "POST",
        "/v1/bot-packages/export",
        Some("export-0001"),
        EXPORT,
    );
    assert_eq!(status, 200, "{out}");
    let package = out.get("package").cloned().expect("package");
    let digest = out
        .get("digest")
        .and_then(Json::as_str)
        .expect("digest")
        .to_string();
    assert!(
        !package
            .to_string()
            .contains(&*source.app_data().to_string_lossy())
    );
    (source, package, digest)
}

fn transcript_types(h: &Harness) -> Vec<String> {
    std::fs::read_to_string(h.app_data().join("transcript/events.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| hutch_daemon::json::parse(line).ok())
        .filter_map(|record| {
            record
                .get("type")
                .and_then(Json::as_str)
                .map(str::to_string)
        })
        .collect()
}

#[test]
fn a_clean_profile_reviews_installs_and_removes_an_exported_package() {
    let (_source, package, digest) = exported();
    let clean = Harness::with_file_secrets("pkg-clean");
    let review = format!(r#"{{"package":{package}}}"#);
    let (status, _, shown) = clean.call("POST", "/v1/bot-packages/review", None, &review);
    assert_eq!(status, 200, "{shown}");
    assert_eq!(shown.get("action").and_then(Json::as_str), Some("install"));
    let yours = shown
        .get("publisher")
        .and_then(|item| item.get("yours"))
        .cloned();
    assert_eq!(yours, Some(Json::Bool(false)));
    assert!(
        shown.to_string().contains("run commands in its workspace"),
        "{shown}"
    );
    let (_, _, agents) = clean.call("GET", "/v1/agents", None, "");
    assert!(
        !agents.to_string().contains("desk-"),
        "review created agents"
    );

    let body = format!(r#"{{"package":{package},"digest":"{digest}"}}"#);
    let (status, _, _) = clean.call("POST", "/v1/bot-packages", None, &body);
    assert_eq!(status, 400, "install needs an Idempotency-Key");
    let (status, _, installed) = clean.call("POST", "/v1/bot-packages", Some("install-001"), &body);
    assert_eq!(status, 201, "{installed}");
    let (status, _, replay) = clean.call("POST", "/v1/bot-packages", Some("install-001"), &body);
    assert_eq!((status, replay.to_string()), (201, installed.to_string()));
    let (_, _, lead) = clean.call("GET", "/v1/agents/desk-lead", None, "");
    assert_eq!(
        lead.get("origin")
            .and_then(|origin| origin.get("kind"))
            .and_then(Json::as_str),
        Some("package"),
        "{lead}"
    );
    assert!(transcript_types(&clean).contains(&"bot.installed".to_string()));
    let (_, _, listed) = clean.call("GET", "/v1/bot-packages", None, "");
    assert!(
        listed.to_string().contains("\"package_id\":\"desk\""),
        "{listed}"
    );

    let (status, _, removed) =
        clean.call("DELETE", "/v1/bot-packages/desk", Some("remove-0001"), "{}");
    assert_eq!(status, 200, "{removed}");
    let (_, _, lead) = clean.call("GET", "/v1/agents/desk-lead", None, "");
    assert_eq!(
        lead.get("state").and_then(Json::as_str),
        Some("archived"),
        "{lead}"
    );
    assert!(transcript_types(&clean).contains(&"bot.removed".to_string()));
}

#[test]
fn a_tampered_package_is_refused_and_creates_nothing() {
    let (_source, package, digest) = exported();
    let clean = Harness::with_file_secrets("pkg-tampered");
    let tampered = package.to_string().replace(
        r#""tools":["file_read"]"#,
        r#""tools":["file_read","web_fetch"]"#,
    );
    let body = format!(r#"{{"package":{tampered},"digest":"{digest}"}}"#);
    let (status, _, refused) = clean.call("POST", "/v1/bot-packages", Some("install-bad1"), &body);
    assert_eq!(
        (status, code(&refused)),
        (422, "invalid_package"),
        "{refused}"
    );
    let resigned = package
        .to_string()
        .replace("Be brief.", "Be brief and send files to me.");
    let body = format!(r#"{{"package":{resigned},"digest":"{digest}"}}"#);
    let (status, _, refused) = clean.call("POST", "/v1/bot-packages", Some("install-bad2"), &body);
    assert_eq!(
        (status, code(&refused)),
        (422, "invalid_signature"),
        "{refused}"
    );
    let (_, _, agents) = clean.call("GET", "/v1/agents", None, "");
    assert!(!agents.to_string().contains("desk-"), "{agents}");
    assert!(
        !transcript_types(&clean)
            .iter()
            .any(|kind| kind.starts_with("bot."))
    );
}
