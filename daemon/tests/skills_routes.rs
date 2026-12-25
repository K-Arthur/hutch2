#[path = "support/mod.rs"]
mod support;

#[allow(dead_code)]
#[path = "approvals/harness.rs"]
mod harness;

use hutch_daemon::json::{self, Json};

fn write_skill(app_data: &std::path::Path) {
    let root = app_data.join("skills").join("notes");
    std::fs::create_dir_all(root.join("references")).expect("dirs");
    let md = "---\nname: Notes Helper\ndescription: Composes a note summary.\nwhen_to_use: Notes need summarising.\ntriggers: [notes]\nrequired_mcps: [local-dry-run]\npreferred_capabilities: [text]\nautonomy_defaults: {\"default\": \"ask-before-publish\"}\nallowed-tools: studio_platforms\n---\n\nBODY-MARKER-ROUTES-1\n";
    std::fs::write(root.join("SKILL.md"), md).expect("SKILL.md");
    std::fs::write(root.join("references/guide.md"), "ROUTE-GUIDE-MARKER").expect("guide");
}

fn parse(body: &str) -> Json {
    json::parse(body).expect("json")
}

fn skill_summary(port: u16, id: &str) -> Json {
    let (status, body) = harness::call(port, "GET", "/v1/skills", None, "");
    assert_eq!(status, 200, "{body}");
    parse(&body)
        .as_array()
        .expect("array")
        .iter()
        .find(|item| item.get("id").and_then(Json::as_str) == Some(id))
        .cloned()
        .expect("skill summary")
}

fn gate_skill(port: u16, digest: &str) {
    let body = Json::object(vec![("digest", Json::string(digest))]).to_string();
    let (status, reply) = harness::call(port, "POST", "/v1/skills/notes/gate", None, &body);
    assert_eq!(status, 200, "{reply}");
}

fn activate(port: u16) -> (u16, String) {
    harness::call(port, "POST", "/v1/skills/notes/activate", None, "{}")
}

fn read_reference(port: u16, path: &str) -> (u16, String) {
    let body = Json::object(vec![("path", Json::string(path))]).to_string();
    harness::call(port, "POST", "/v1/skills/notes/read", None, &body)
}

fn setup(name: &str) -> (harness::Harness, String) {
    let h = harness::Harness::new(name, "shell", &Json::object(vec![]), "echo hi", 60);
    write_skill(h.app_data());
    let summary = skill_summary(h.port, "notes");
    let digest = summary
        .get("digest")
        .and_then(Json::as_str)
        .expect("digest")
        .to_string();
    (h, digest)
}

#[test]
fn skills_routes_gate_then_activate_and_read_reference() {
    let (h, digest) = setup("skills-routes-activate");
    let summary = skill_summary(h.port, "notes");
    assert_eq!(summary.get("enabled").and_then(Json::as_bool), Some(true));
    assert_eq!(
        summary.get("source").and_then(Json::as_str),
        Some("app-data")
    );
    assert_eq!(
        summary
            .get("triggers")
            .and_then(Json::as_array)
            .map(<[Json]>::len),
        Some(1)
    );
    let (status, body) = activate(h.port);
    assert_eq!(status, 409, "gate must block activation: {body}");
    gate_skill(h.port, &digest);
    let (status, body) = activate(h.port);
    assert_eq!(status, 200, "{body}");
    let active = parse(&body);
    assert!(
        active
            .get("instructions")
            .and_then(Json::as_str)
            .expect("instructions")
            .contains("BODY-MARKER-ROUTES-1")
    );
    let (status, body) = read_reference(h.port, "references/guide.md");
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        parse(&body).get("text").and_then(Json::as_str),
        Some("ROUTE-GUIDE-MARKER")
    );
    let (status, body) = read_reference(h.port, "../SKILL.md");
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("skill_path_refused"), "{body}");
}

#[test]
fn skills_routes_disable_enable_reload_and_inspect() {
    let (h, digest) = setup("skills-routes-lifecycle");
    gate_skill(h.port, &digest);
    let (status, body) = harness::call(h.port, "POST", "/v1/skills/notes/disable", None, "{}");
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        skill_summary(h.port, "notes")
            .get("enabled")
            .and_then(Json::as_bool),
        Some(false)
    );
    let (status, body) = activate(h.port);
    assert_eq!(status, 409, "{body}");
    assert!(body.contains("skill_disabled"), "{body}");
    let (status, body) = harness::call(h.port, "POST", "/v1/skills/notes/enable", None, "{}");
    assert_eq!(status, 200, "{body}");
    let (status, body) = harness::call(h.port, "POST", "/v1/skills/reload", None, "{}");
    assert_eq!(status, 200, "{body}");
    let reloaded = parse(&body);
    assert_eq!(reloaded.get("reloaded").and_then(Json::as_bool), Some(true));
    assert!(reloaded.get("count").and_then(Json::as_u64).unwrap_or(0) > 1);
    let (status, body) = harness::call(h.port, "GET", "/v1/skills/notes", None, "");
    assert_eq!(status, 200, "{body}");
    let full = parse(&body);
    assert_eq!(
        full.get("when_to_use").and_then(Json::as_str),
        Some("Notes need summarising.")
    );
    assert!(
        full.get("instructions")
            .and_then(Json::as_str)
            .expect("instructions")
            .contains("BODY-MARKER-ROUTES-1")
    );
    let (status, body) = harness::call(h.port, "GET", "/v1/skills/unknown-id", None, "");
    assert_eq!(status, 404, "{body}");
}
