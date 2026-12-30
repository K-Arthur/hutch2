//! Per-assistant allowed sites over the computer routes: add, replay, remove
//! and the policy-intersection status on a real daemon process.

use hutch_daemon::json::Json;

use crate::harness::{Harness, manual_schedule, response_json};
use crate::routines::QUIET_ACP;

fn setup(name: &str) -> Harness {
    let harness = Harness::new(name, QUIET_ACP, 60);
    harness.write_bot("alpha", manual_schedule(), vec![], "alpha browses");
    let workspace = harness.app_data().join("workspace");
    let policy = format!(
        r#"{{
          "policy_version": "1.1.0",
          "workspace": "{}",
          "park_ttl_seconds": 60,
          "barred_classes": ["sign"],
          "allowlists": {{
            "paths": [],
            "commands": [],
            "domains": [
              {{"id": "shop", "value": "shop.example.com", "include_subdomains": true, "auto_allow": true}},
              {{"id": "docs", "value": "docs.python.org", "include_subdomains": false, "auto_allow": false}},
              {{"id": "other", "value": "other.example.com", "include_subdomains": true, "auto_allow": true}}
            ]
          }},
          "caps": {{}},
          "profile_by_bot": {{}}
        }}"#,
        workspace.display()
    );
    std::fs::write(harness.app_data().join("policy/policy.json"), policy).expect("policy");
    harness
}

fn site_values(access: &Json) -> Vec<String> {
    access
        .get("allowed_sites")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("value").and_then(Json::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn added(harness: &Harness, key: &str, body: &str) -> Json {
    let (status, reply) = harness.post("/v1/agents/alpha/computer/sites", Some(key), body);
    assert_eq!(status, 200, "{reply}");
    response_json(&reply)
}

#[test]
fn adding_a_site_stores_it_in_the_agent_grant_once() {
    let harness = setup("computer-sites-add");
    let (_, before) = harness.get("/v1/agents/alpha/computer");
    assert!(site_values(&response_json(&before)).is_empty());

    let access = added(
        &harness,
        "site-add-0001",
        r#"{"value":"shop.example.com","include_subdomains":true}"#,
    );
    let sites = access
        .get("allowed_sites")
        .and_then(Json::as_array)
        .expect("sites");
    assert_eq!(sites.len(), 1, "{access}");
    assert_eq!(
        sites[0].get("value").and_then(Json::as_str),
        Some("shop.example.com")
    );
    assert_eq!(
        sites[0].get("include_subdomains").and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(
        sites[0].get("allowed_by_policy").and_then(Json::as_bool),
        Some(true),
        "{access}"
    );
    assert!(
        sites[0]
            .get("added_at")
            .and_then(Json::as_str)
            .is_some_and(|at| !at.is_empty())
    );

    let (_, replay) = harness.post(
        "/v1/agents/alpha/computer/sites",
        Some("site-add-0001"),
        r#"{"value":"other.example.com"}"#,
    );
    assert_eq!(
        site_values(&response_json(&replay)),
        vec!["shop.example.com".to_string()],
        "a replayed key must not add the second site"
    );
    let stored =
        std::fs::read_to_string(harness.app_data().join("bots/alpha.json")).expect("bot config");
    assert!(stored.contains("\"schema_version\":\"1.3.0\""), "{stored}");
    assert!(stored.contains("\"allowed_domains\""), "{stored}");
    assert!(stored.contains("shop.example.com"), "{stored}");
}

#[test]
fn a_site_outside_the_policy_is_stored_but_stays_refused() {
    let harness = setup("computer-sites-outside");
    let access = added(
        &harness,
        "site-add-0001",
        r#"{"value":"not-in-policy.example.com"}"#,
    );
    let sites = access
        .get("allowed_sites")
        .and_then(Json::as_array)
        .expect("sites");
    let extra = sites
        .iter()
        .find(|site| site.get("value").and_then(Json::as_str) == Some("not-in-policy.example.com"))
        .expect("stored site");
    assert_eq!(
        extra.get("allowed_by_policy").and_then(Json::as_bool),
        Some(false),
        "{access}"
    );
}

#[test]
fn bad_site_bodies_keys_and_unknown_agents_are_refused() {
    let harness = setup("computer-sites-refused");
    for (key, body, wanted) in [
        ("site-bad-0001", r#"{"value":"shop.example.com/evil"}"#, 422),
        ("site-bad-0002", r#"{"value":"*.example.com"}"#, 422),
        (
            "site-bad-0003",
            r#"{"value":"shop.example.com","extra":true}"#,
            400,
        ),
    ] {
        let (status, reply) = harness.post("/v1/agents/alpha/computer/sites", Some(key), body);
        assert_eq!(status, wanted, "{body}: {reply}");
    }
    let (status, body) = harness.post(
        "/v1/agents/alpha/computer/sites",
        None,
        r#"{"value":"docs.python.org"}"#,
    );
    assert_eq!(status, 400, "a change needs a key: {body}");
    let (status, _) = harness.post(
        "/v1/agents/nobody/computer/sites",
        Some("site-nobody-001"),
        r#"{"value":"docs.python.org"}"#,
    );
    assert_eq!(status, 404);
}

#[test]
fn removing_a_site_takes_it_out_of_the_grant() {
    let harness = setup("computer-sites-remove");
    let _ = added(&harness, "site-add-0001", r#"{"value":"shop.example.com"}"#);
    let _ = added(&harness, "site-add-0002", r#"{"value":"docs.python.org"}"#);
    let (status, body) = harness.post(
        "/v1/agents/alpha/computer/sites/remove",
        Some("site-remove-01"),
        r#"{"value":"shop.example.com"}"#,
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        site_values(&response_json(&body)),
        vec!["docs.python.org".to_string()]
    );
    let (_, again) = harness.post(
        "/v1/agents/alpha/computer/sites/remove",
        Some("site-remove-02"),
        r#"{"value":"not-listed.example.com"}"#,
    );
    assert_eq!(
        site_values(&response_json(&again)),
        vec!["docs.python.org".to_string()]
    );
}
