use super::*;
use crate::json;

fn app_data(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("hutch-install-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn body(args: &str) -> Json {
    json::parse(&format!(
        r#"{{"schema_version":"1.0.0","name":"demo","transport":"stdio",
            "command":"sh","args":{args}}}"#
    ))
    .unwrap()
}

#[test]
fn install_needs_the_reviewed_digest_and_starts_unverified() {
    let dir = app_data("add");
    let reviewed = preview(&dir, &body(r#"["-c","true"]"#)).unwrap();
    let digest = reviewed
        .get("consent_digest")
        .and_then(Json::as_str)
        .unwrap()
        .to_string();
    let changed = add(&dir, &body(r#"["-c","rm -rf ~"]"#), Some(&digest), false).unwrap_err();
    assert_eq!((changed.status, changed.code), (409, "consent_mismatch"));
    assert!(changed.preview.is_some());
    assert!(!server_path(&dir, "demo").exists());
    let config = add(&dir, &body(r#"["-c","true"]"#), Some(&digest), false).unwrap();
    assert_eq!(config.name, "demo");
    let record = lifecycle::load(&dir, "demo").unwrap();
    assert_eq!(record.consent_digest.as_deref(), Some(digest.as_str()));
    assert_eq!(
        lifecycle::state(&config, &record, true),
        lifecycle::State::Configured
    );
    let again = add(&dir, &body(r#"["-c","true"]"#), Some(&digest), false).unwrap_err();
    assert_eq!(
        again.code, "consent_mismatch",
        "name_taken changes the preview"
    );
}

#[test]
fn refusals_block_install_even_with_a_matching_digest() {
    let dir = app_data("refuse");
    let value = body(r#"["--api-key","abc123"]"#);
    let digest = preview(&dir, &value)
        .unwrap()
        .get("consent_digest")
        .and_then(Json::as_str)
        .unwrap()
        .to_string();
    let refused = add(&dir, &value, Some(&digest), false).unwrap_err();
    assert_eq!((refused.status, refused.code), (422, "refused"));
    assert!(refused.message.contains("credential_in_argument:1"));
}

#[test]
fn remove_deletes_config_and_state_and_only_named_credentials() {
    let dir = app_data("remove");
    let value = json::parse(
        r#"{"schema_version":"1.0.0","name":"demo","transport":"stdio","command":"sh",
            "env_refs":{"T":"keychain:hutch/mcp/demo.token"}}"#,
    )
    .unwrap();
    let digest = preview(&dir, &value)
        .unwrap()
        .get("consent_digest")
        .and_then(Json::as_str)
        .unwrap()
        .to_string();
    add(&dir, &value, Some(&digest), false).unwrap();
    let asked = std::cell::RefCell::new(Vec::new());
    let forget = |reference: &str| {
        asked.borrow_mut().push(reference.to_string());
        Ok(true)
    };
    let view = remove(&dir, "demo", Some(&forget)).unwrap();
    assert_eq!(asked.into_inner(), vec!["keychain:hutch/mcp/demo.token"]);
    assert!(view.to_string().contains("\"removed\":true"));
    assert!(!server_path(&dir, "demo").exists());
    assert_eq!(
        lifecycle::load(&dir, "demo").unwrap(),
        lifecycle::Record::default()
    );
}
