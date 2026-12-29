//! Managed skill routes without the network: listing, recovery, refusing a
//! folder Hutch did not install, refusing a non-https source, and the
//! `.hutch` area never showing up as a skill.

#[path = "support/mod.rs"]
mod support;

#[allow(dead_code)]
#[path = "approvals/harness.rs"]
mod harness;

use hutch_daemon::json::{self, Json};

fn call(port: u16, method: &str, path: &str, body: &str) -> (u16, Json) {
    let (status, text) = harness::call(port, method, path, None, body);
    (status, json::parse(&text).unwrap_or(Json::Null))
}

#[test]
fn managed_routes_refuse_what_hutch_does_not_own() {
    let h = harness::Harness::new(
        "skills-manage",
        "shell",
        &Json::object(vec![]),
        "echo hi",
        60,
    );
    let port = h.port;
    let skills = h.app_data().join("skills");
    std::fs::create_dir_all(skills.join("mine")).unwrap();
    std::fs::write(
        skills.join("mine/SKILL.md"),
        "---\nname: mine\n---\nHand made.\n",
    )
    .unwrap();
    std::fs::create_dir_all(skills.join(".hutch/stage")).unwrap();

    let (status, list) = call(port, "GET", "/v1/skills", "");
    assert_eq!(status, 200, "{list}");
    assert!(list.to_string().contains("\"mine\""));
    assert!(!list.to_string().contains(".hutch"));
    assert_eq!(
        call(port, "GET", "/v1/skills/managed", "").1.to_string(),
        "[]"
    );
    assert_eq!(
        call(port, "GET", "/v1/skills/recovery", "").1.to_string(),
        "[]"
    );

    let (status, refused) = call(port, "DELETE", "/v1/skills/mine", "");
    assert_eq!(status, 409, "{refused}");
    assert_eq!(
        refused.get("code").and_then(Json::as_str),
        Some("not_managed")
    );
    assert!(skills.join("mine/SKILL.md").is_file());
    let (status, _) = call(port, "POST", "/v1/skills/mine/rollback", "");
    assert_eq!(status, 409);

    let plain = r#"{"repo":"http://93.184.216.34/o/r","reference":"main","folder":"x"}"#;
    let (status, refused) = call(port, "POST", "/v1/skills/install/stage", plain);
    assert_eq!(status, 502, "{refused}");
    assert!(refused.to_string().contains("https"), "{refused}");
    let (status, _) = call(
        port,
        "POST",
        "/v1/skills/install/nope/commit",
        r#"{"digest":"x"}"#,
    );
    assert_eq!(status, 404);
}
