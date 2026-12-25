#[path = "support/mod.rs"]
mod support;

#[allow(dead_code)]
#[path = "approvals/harness.rs"]
mod harness;

use hutch_daemon::json::{self, Json};

use harness::{Harness, call, get};

fn harness(name: &str) -> Harness {
    Harness::new(
        name,
        "shell",
        &Json::object(vec![("command", Json::string("true"))]),
        "true",
        30,
    )
}

fn entry<'a>(list: &'a Json, id: &str) -> &'a Json {
    list.as_array()
        .expect("array")
        .iter()
        .find(|item| item.get("id").and_then(Json::as_str) == Some(id))
        .unwrap_or_else(|| panic!("no ready-made {id}"))
}

fn skill_ids(entry: &Json) -> Vec<String> {
    entry
        .get("skills")
        .and_then(Json::as_array)
        .expect("skills")
        .iter()
        .map(|skill| {
            skill
                .get("id")
                .and_then(Json::as_str)
                .expect("skill id")
                .to_string()
        })
        .collect()
}

#[test]
fn lists_studio_and_planner_as_not_added() {
    let h = harness("ready-made-list");
    let list = get(h.port, "/v1/ready-made");
    assert_eq!(list.as_array().expect("array").len(), 2);
    let studio = entry(&list, "studio");
    assert_eq!(studio.get("name").and_then(Json::as_str), Some("Studio"));
    assert_eq!(studio.get("face").and_then(Json::as_str), Some("triangle"));
    assert_eq!(studio.get("added").and_then(Json::as_bool), Some(false));
    assert_eq!(
        skill_ids(studio),
        vec![
            "creator-edit-video",
            "creator-qc-and-fix",
            "creator-platform-specs"
        ]
    );
    let planner = entry(&list, "planner");
    assert_eq!(planner.get("face").and_then(Json::as_str), Some("pebble"));
    assert_eq!(
        skill_ids(planner),
        vec!["creator-content-plan", "creator-platform-specs"]
    );
}

fn assert_bridge_tools(tools: &[&str]) {
    assert!(tools.contains(&"skill.creator-edit-video"), "{tools:?}");
    assert!(
        !tools.iter().any(|tool| tool.starts_with("mcp.")),
        "no MCP tool is granted until a preset is turned on: {tools:?}"
    );
    assert!(
        tools.contains(&"hutch.video_tool_preflight") && tools.contains(&"hutch.media_probe"),
        "the editor can use the Hutch tools its skills name: {tools:?}"
    );
    for decision in [
        "edit_plan_approve",
        "studio_item_approve",
        "studio_item_submit",
        "studio_item_schedule",
        "studio_item_publish",
    ] {
        assert!(
            !tools.contains(&format!("hutch.{decision}").as_str()),
            "{decision} is the person's decision and is never granted: {tools:?}"
        );
    }
}

#[test]
fn adding_studio_creates_the_bot_and_its_skills_but_none_are_allowed_yet() {
    let h = harness("ready-made-add");
    let (status, body) = call(h.port, "POST", "/v1/ready-made/studio/add", None, "{}");
    assert_eq!(status, 201, "{body}");
    let added = json::parse(&body).expect("json");
    assert_eq!(
        added.get("bot_id").and_then(Json::as_str),
        Some("studio"),
        "{body}"
    );
    let skills = added
        .get("skills")
        .and_then(Json::as_array)
        .expect("skills");
    assert_eq!(skills.len(), 3);
    for skill in skills {
        assert_eq!(
            skill.get("needs_review").and_then(Json::as_bool),
            Some(true),
            "no skill is allowed before the user reads it: {body}"
        );
        assert!(
            skill
                .get("digest")
                .and_then(Json::as_str)
                .is_some_and(|d| !d.is_empty())
        );
    }

    let bot = get(h.port, "/v1/bots/studio");
    assert_eq!(bot.get("name").and_then(Json::as_str), Some("Studio"));
    let tools: Vec<&str> = bot
        .get("tools")
        .and_then(Json::as_array)
        .expect("tools")
        .iter()
        .filter_map(Json::as_str)
        .collect();
    assert_bridge_tools(&tools);

    let stored = get(h.port, "/v1/skills/creator-edit-video");
    let gate = stored.get("gate").expect("gate");
    assert_eq!(
        gate.get("passed").and_then(Json::as_bool),
        Some(false),
        "{stored}"
    );
}

#[test]
fn the_user_allows_a_shipped_skill_through_the_existing_gate() {
    let h = harness("ready-made-gate");
    let (status, _) = call(h.port, "POST", "/v1/ready-made/studio/add", None, "{}");
    assert_eq!(status, 201);
    let stored = get(h.port, "/v1/skills/creator-edit-video");
    let digest = stored
        .get("digest")
        .and_then(Json::as_str)
        .expect("digest")
        .to_string();
    let body = Json::object(vec![("digest", Json::string(&digest))]).to_string();
    let (status, reply) = call(
        h.port,
        "POST",
        "/v1/skills/creator-edit-video/gate",
        None,
        &body,
    );
    assert_eq!(status, 200, "{reply}");
    let after = get(h.port, "/v1/skills/creator-edit-video");
    assert_eq!(
        after
            .get("gate")
            .and_then(|gate| gate.get("passed"))
            .and_then(Json::as_bool),
        Some(true)
    );
}

#[test]
fn adding_twice_conflicts_and_shared_skills_are_installed_once() {
    let h = harness("ready-made-twice");
    let (status, _) = call(h.port, "POST", "/v1/ready-made/studio/add", None, "{}");
    assert_eq!(status, 201);
    let (status, body) = call(h.port, "POST", "/v1/ready-made/studio/add", None, "{}");
    assert_eq!(status, 409, "{body}");
    assert!(body.contains("ready_made_exists"), "{body}");
    let (status, body) = call(h.port, "POST", "/v1/ready-made/planner/add", None, "{}");
    assert_eq!(
        status, 201,
        "planner shares creator-platform-specs with studio: {body}"
    );
    let list = get(h.port, "/v1/ready-made");
    assert_eq!(
        entry(&list, "studio").get("added").and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(
        entry(&list, "planner").get("added").and_then(Json::as_bool),
        Some(true)
    );
}

#[test]
fn unknown_ready_made_is_not_found() {
    let h = harness("ready-made-unknown");
    let (status, body) = call(h.port, "POST", "/v1/ready-made/nobody/add", None, "{}");
    assert_eq!(status, 404, "{body}");
    assert!(body.contains("unknown_ready_made"), "{body}");
}

fn tool_names(port: u16, path: &str) -> Vec<String> {
    let value = get(port, path);
    let items = value
        .as_array()
        .map(<[Json]>::to_vec)
        .or_else(|| {
            value
                .get("tools")
                .and_then(Json::as_array)
                .map(<[Json]>::to_vec)
        })
        .unwrap_or_else(|| panic!("{path} is not a tool list: {value}"));
    items
        .iter()
        .filter_map(|item| item.get("name").and_then(Json::as_str).map(str::to_string))
        .collect()
}

#[test]
fn shipped_skills_only_declare_tools_the_daemon_really_has() {
    let h = harness("ready-made-tools");
    for id in ["studio", "planner"] {
        let (status, body) = call(
            h.port,
            "POST",
            &format!("/v1/ready-made/{id}/add"),
            None,
            "{}",
        );
        assert_eq!(status, 201, "{body}");
    }
    let mut known = tool_names(h.port, "/v1/media/tools");
    known.extend(tool_names(h.port, "/v1/studio/tools"));
    assert!(known.len() > 20, "tool lists look empty: {}", known.len());
    for skill in [
        "creator-edit-video",
        "creator-qc-and-fix",
        "creator-platform-specs",
        "creator-content-plan",
    ] {
        let stored = get(h.port, &format!("/v1/skills/{skill}"));
        let declared = stored
            .get("declared_tools")
            .and_then(Json::as_array)
            .expect("declared_tools");
        assert!(!declared.is_empty(), "{skill} declares no tools");
        for tool in declared.iter().filter_map(Json::as_str) {
            assert!(
                known.iter().any(|name| name == tool),
                "{skill} declares {tool}, which is not a media or studio tool"
            );
        }
    }
}

fn chosen_workspace(h: &Harness) -> String {
    let policy = std::fs::read_to_string(h.app_data().join("policy/policy.json")).expect("policy");
    let policy = json::parse(&policy).expect("policy json");
    let raw = policy
        .get("workspace")
        .and_then(Json::as_str)
        .expect("workspace");
    std::fs::canonicalize(raw)
        .expect("workspace exists")
        .to_string_lossy()
        .to_string()
}

#[test]
fn the_added_assistant_uses_the_workspace_the_person_chose() {
    let h = harness("ready-made-workspace");
    let (status, body) = call(h.port, "POST", "/v1/ready-made/planner/add", None, "{}");
    assert_eq!(status, 201, "{body}");
    let bot = get(h.port, "/v1/bots/planner");
    assert_eq!(
        bot.get("workspace").and_then(Json::as_str),
        Some(chosen_workspace(&h).as_str()),
        "{bot}"
    );
}

#[test]
fn without_a_chosen_workspace_nothing_is_added_and_the_reason_is_plain() {
    let h = harness("ready-made-no-workspace");
    std::fs::remove_file(h.app_data().join("policy/policy.json")).expect("remove policy");
    let (status, body) = call(h.port, "POST", "/v1/ready-made/studio/add", None, "{}");
    assert_eq!(status, 409, "{body}");
    assert!(body.contains("workspace_not_set"), "{body}");
    assert!(
        !h.app_data().join("skills/creator-edit-video").exists(),
        "a failed add must leave no skill behind"
    );
    let list = get(h.port, "/v1/ready-made");
    assert_eq!(
        entry(&list, "studio").get("added").and_then(Json::as_bool),
        Some(false)
    );
}
