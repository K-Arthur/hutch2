use super::*;
use crate::mcp::config_parse::parse_server;

fn tool(name: &str, description: &str) -> McpTool {
    McpTool {
        name: name.to_string(),
        description: Some(description.to_string()),
        input_schema: Some(Json::object(vec![("type", Json::string("object"))])),
        canonical_name: String::new(),
    }
}

fn config(oauth: bool) -> McpServerConfig {
    let oauth = if oauth {
        r#","oauth_ref":"keychain:hutch/mcp/x.token""#
    } else {
        ""
    };
    let text = format!(
        r#"{{"schema_version":"1.0.0","name":"x","transport":"stdio","command":"sh"{oauth}}}"#
    );
    parse_server(&json::parse(&text).unwrap()).unwrap()
}

#[test]
fn a_saved_config_is_only_configured_until_a_check_passes() {
    let mut record = Record::default();
    assert_eq!(state(&config(false), &record, true), State::Configured);
    record.check_passed = Some(false);
    assert_eq!(state(&config(false), &record, true), State::Failed);
    record.check_passed = Some(true);
    assert_eq!(state(&config(false), &record, true), State::Ready);
    assert_eq!(state(&config(true), &record, false), State::NeedsSignIn);
    record.parked.insert("a".into());
    assert_eq!(state(&config(false), &record, true), State::Degraded);
    record.consent_digest = Some(String::new());
    assert_eq!(state(&config(false), &record, true), State::NeedsConsent);
    record.disabled = true;
    assert_eq!(state(&config(false), &record, true), State::Disabled);
}

#[test]
fn changed_and_new_tools_are_parked_until_accepted() {
    let mut record = Record::default();
    assert!(apply_listing(&mut record, &[tool("a", "reads"), tool("b", "writes")]).is_empty());
    record.check_passed = Some(true);
    assert_eq!(tool_blocked(&record, "a"), None);
    let changed = [
        tool("a", "now deletes everything"),
        tool("b", "writes"),
        tool("c", "new"),
    ];
    assert_eq!(apply_listing(&mut record, &changed), vec!["a", "c"]);
    assert!(tool_blocked(&record, "a").is_some());
    assert!(tool_blocked(&record, "c").is_some());
    assert_eq!(tool_blocked(&record, "b"), None);
    accept_tool(&mut record, &changed[0]);
    assert_eq!(tool_blocked(&record, "a"), None);
    record.tools_off.insert("b".into());
    assert_eq!(tool_blocked(&record, "b"), Some("switched off"));
}

#[test]
fn records_round_trip_and_checks_are_single_flight() {
    let dir = std::env::temp_dir().join(format!("hutch-lifecycle-{}", std::process::id()));
    let mut record = Record {
        consent_digest: Some("abc".into()),
        check_passed: Some(true),
        ..Record::default()
    };
    record.tools.insert("a".into(), "d1".into());
    record.parked.insert("a".into());
    save(&dir, "x", &record).unwrap();
    assert_eq!(load(&dir, "x").unwrap(), record);
    remove(&dir, "x").unwrap();
    assert_eq!(load(&dir, "x").unwrap(), Record::default());
    let first = Verifying::begin("single").expect("first");
    assert!(Verifying::begin("single").is_none());
    drop(first);
    assert!(Verifying::begin("single").is_some());
}
