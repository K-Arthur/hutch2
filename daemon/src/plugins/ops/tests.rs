use super::*;

#[test]
fn the_verify_listing_is_read_line_by_line() {
    let out = "Installed plugins:\n  bluesky v0.4.1 — Bluesky channel plugin. [loads]\n  odd v1.0.0 — Broken. [does not load: wit mismatch]\n";
    let list = parse_list(out);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].get("name").and_then(Json::as_str), Some("bluesky"));
    assert_eq!(list[0].get("loads").and_then(Json::as_bool), Some(true));
    assert_eq!(list[1].get("loads").and_then(Json::as_bool), Some(false));
    assert!(parse_list("No plugins installed.\n").is_empty());
}

#[test]
fn the_digest_covers_what_the_person_approved() {
    let entry = Entry {
        name: "bluesky".to_string(),
        version: "0.4.1".to_string(),
        description: String::new(),
        author: String::new(),
        capabilities: vec!["channel".to_string()],
        provides: String::new(),
        package_url: "https://x.test/a.zip".to_string(),
        sha256: "ab".repeat(32),
    };
    let mut other = entry.clone();
    other.sha256 = "cd".repeat(32);
    assert_ne!(digest(&entry), digest(&other));
    other = entry.clone();
    other.capabilities.push("tool".to_string());
    assert_ne!(digest(&entry), digest(&other));
}

#[test]
fn trusted_keys_are_written_into_the_closed_section_only() {
    let dir = std::env::temp_dir().join(format!("hutch-plugin-sync-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let base = format!(
        "schema_version = 4\n{}\n[mcp]\nenabled = true\n",
        policy::zeroclaw_section(&[])
    );
    std::fs::write(dir.join("config.toml"), &base).unwrap();
    let key = "ab".repeat(32);
    assert!(sync_config(&dir, std::slice::from_ref(&key)).unwrap());
    assert!(policy::config_is_closed(&dir, std::slice::from_ref(&key)));
    let text = std::fs::read_to_string(dir.join("config.toml")).unwrap();
    assert!(text.ends_with("[mcp]\nenabled = true\n"), "{text}");
    assert!(sync_config(&dir, &[]).unwrap());
    assert!(policy::config_is_closed(&dir, &[]));
    std::fs::write(dir.join("config.toml"), "schema_version = 4\n").unwrap();
    assert!(!sync_config(&dir, &[key]).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}
