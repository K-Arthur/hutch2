use super::*;
use crate::json::Json;
use hutch_policy::ActionClass;

fn slot<'a>(registry: &'a Registry, run: &str) -> SlotGuard<'a> {
    registry
        .open_slot(run, "studio", vec!["media_probe".to_string()])
        .expect("slot")
}

#[test]
fn claiming_needs_the_bootstrap_token_and_an_open_slot() {
    let registry = Registry::new();
    assert_eq!(
        registry.claim(registry.bootstrap()),
        Err(Refusal::NoOpenSession)
    );
    let _slot = slot(&registry, "run-1");
    assert_eq!(registry.claim("guess"), Err(Refusal::BadCredential));
    assert_eq!(registry.claim(""), Err(Refusal::BadCredential));
    let (session, grant) = registry.claim(registry.bootstrap()).expect("claim");
    assert_eq!(grant.run_id, "run-1");
    assert_eq!(grant.bot_id, "studio");
    assert_eq!(grant.tools, vec!["media_probe"]);
    assert_eq!(registry.resolve(&session), Some(grant));
}

#[test]
fn a_slot_can_be_claimed_once_and_the_bootstrap_token_is_not_a_session() {
    let registry = Registry::new();
    let _slot = slot(&registry, "run-1");
    registry.claim(registry.bootstrap()).expect("first claim");
    assert_eq!(
        registry.claim(registry.bootstrap()),
        Err(Refusal::AlreadyClaimed)
    );
    assert_eq!(
        registry.resolve(registry.bootstrap()),
        None,
        "the token in the agent's environment must never act as a session"
    );
}

#[test]
fn a_session_outlives_its_slot_and_dies_with_its_run() {
    let registry = Registry::new();
    let session = {
        let _slot = slot(&registry, "run-1");
        registry.claim(registry.bootstrap()).expect("claim").0
    };
    assert!(
        registry.resolve(&session).is_some(),
        "slot closed, session lives"
    );
    assert!(registry.run_offers("run-1", "media_probe"));
    assert!(!registry.run_offers("run-1", "edit_plan_approve"));
    assert!(!registry.run_offers("run-2", "media_probe"));
    registry.revoke_run("run-1");
    assert_eq!(registry.resolve(&session), None);
    assert!(!registry.run_offers("run-1", "media_probe"));
    let _again = slot(&registry, "run-2");
    assert_eq!(
        registry
            .claim(registry.bootstrap())
            .expect("claim")
            .1
            .run_id,
        "run-2",
        "the next run gets its own session"
    );
}

#[test]
fn sessions_open_one_at_a_time() {
    let registry = Registry::short_wait();
    let first = slot(&registry, "run-1");
    let waited = registry.open_slot("run-2", "studio", Vec::new());
    assert!(waited.is_err(), "a second slot must not overlap the first");
    drop(first);
    assert!(registry.open_slot("run-2", "studio", Vec::new()).is_ok());
}

#[test]
fn only_read_and_write_tools_can_be_offered_and_person_only_ones_never() {
    let list = |entries: Vec<(&str, &str)>| {
        Json::Array(
            entries
                .into_iter()
                .map(|(name, class)| {
                    Json::object(vec![
                        ("name", Json::string(name)),
                        ("description", Json::string("d")),
                        ("action_class", Json::string(class)),
                        ("input_schema", Json::object(vec![])),
                    ])
                })
                .collect(),
        )
    };
    let media = list(vec![
        ("media_probe", "read"),
        ("media_render_preview", "render"),
        ("edit_plan_approve", "workspace_write"),
    ]);
    let studio = list(vec![
        ("studio_plan_create", "workspace_write"),
        ("studio_item_publish", "send"),
        ("studio_videogen_draft", "pay"),
        ("studio_item_schedule", "workspace_write"),
    ]);
    let parsed = parse_catalog(&media, &studio);
    let names: Vec<&str> = parsed.iter().map(|tool| tool.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["media_probe", "media_render_preview", "studio_plan_create"]
    );
    assert_eq!(parsed[0].class, ActionClass::Read);
    assert_eq!(parsed[1].class, ActionClass::Write);
}

#[test]
fn the_real_catalog_offers_the_creator_tools_and_none_of_the_decisions() {
    let names: Vec<&str> = catalog().iter().map(|tool| tool.name.as_str()).collect();
    for wanted in [
        "video_tool_preflight",
        "media_probe",
        "edit_plan_create",
        "cut_and_render",
        "delivery_check",
        "studio_plan_create",
        "studio_item_draft",
    ] {
        assert!(
            names.contains(&wanted),
            "{wanted} is missing from {names:?}"
        );
    }
    for forbidden in PERSON_ONLY {
        assert!(
            !names.contains(forbidden),
            "{forbidden} must never be offered"
        );
    }
    for tool in catalog() {
        // A browser tool's listed class is only its default: each call is
        // classed from the page at call time (computer/classify.rs), which
        // can make it Send, Pay, Sign or Delete. Upload always sends and
        // download always writes, so those listed defaults are allowed too;
        // no listed tool is ever Pay, Sign or Delete.
        let allowed = match tool.origin {
            Origin::Computer => matches!(
                tool.class,
                ActionClass::Read | ActionClass::Network | ActionClass::Send | ActionClass::Write
            ),
            Origin::Mail if tool.name == "mail_send" => tool.class == ActionClass::Send,
            _ => matches!(tool.class, ActionClass::Read | ActionClass::Write),
        };
        assert!(allowed, "{} has class {}", tool.name, tool.class);
    }
}

#[test]
fn grants_for_declared_tools_skip_unknown_and_person_only_names() {
    let declared: Vec<String> = [
        "media_probe",
        "edit_plan_approve",
        "not_a_tool",
        "media_probe",
    ]
    .iter()
    .map(|name| name.to_string())
    .collect();
    assert_eq!(grants_for_declared(&declared), vec!["hutch.media_probe"]);
}

#[test]
fn a_permission_request_names_a_bridge_tool_by_its_agent_prefix() {
    assert_eq!(permission_tool("hutch__media_probe"), Some("media_probe"));
    assert_eq!(permission_tool("shell"), None);
    assert_eq!(permission_tool("hutch.media_probe"), None);
}
