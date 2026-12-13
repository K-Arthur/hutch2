use super::*;

#[test]
fn missing_policy_fails_closed() {
    let directory = std::env::temp_dir().join(format!(
        "hutch-policy-config-{}-{}",
        std::process::id(),
        crate::time::unix_millis()
    ));
    std::fs::create_dir_all(&directory).expect("dir");
    let files = PolicyFiles::load(&directory);
    assert!(!files.config.available);
    assert!(files.config.unavailable_reason.is_some());
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn a_malformed_profile_fails_closed_when_referenced() {
    let mut files = PolicyFiles {
        config: PolicyConfig::fail_closed("test"),
        workspace: PathBuf::from("/"),
        profile_by_bot: BTreeMap::from([("bot".to_string(), "p".to_string())]),
        profiles: BTreeMap::new(),
        profile_errors: BTreeMap::from([("p".to_string(), "bad".to_string())]),
        notes: Vec::new(),
    };
    files.config.available = true;
    match files.profile_for_bot("bot") {
        ProfileLookup::Invalid(reason) => assert!(reason.contains("bad")),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn a_profile_cannot_drop_narrows_only() {
    let value = json::parse(
        r#"{"id":"p","bot_id":"b","narrows_only":false,"source":"x","approved_at":"2026-12-12T00:00:00Z","tiers":{"reads_freely":[],"writes_with_approval":[],"always_parked":[],"never_allowed":[]}}"#,
    )
    .expect("json");
    assert!(parse_profile(&value).is_err());
}
