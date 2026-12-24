use super::*;

#[test]
fn redacts_a_secret_in_a_provider_error() {
    assert_eq!(
        redact("bad key sk-test-123", "sk-test-123"),
        "bad key [redacted]"
    );
}

#[test]
fn summary_accepts_env_credential_references_from_the_provider_record() {
    let dir = std::env::temp_dir().join(format!(
        "hutch-provider-summary-{}-{}",
        std::process::id(),
        setup::now_unix()
    ));
    std::fs::create_dir_all(dir.join("providers")).expect("providers dir");
    std::fs::create_dir_all(dir.join("desktop")).expect("desktop");
    std::fs::write(
        dir.join("router.json"),
        json!({
            "contract_version": "1.1.0",
            "provider_order": ["envcloud"],
            "difficulty_rules": [],
            "bots": {"default": {"sticky": true, "provider": "envcloud", "model": "m"}},
            "pinned_notes": {}
        })
        .to_string(),
    )
    .expect("router");
    std::fs::write(
        dir.join("desktop/onboarding.json"),
        json!({"provider": "envcloud", "test_run_id": "run-test"}).to_string(),
    )
    .expect("marker");
    let write_provider = |reference: &str| {
        let provider = json!({
            "contract_version": "1.1.0",
            "provider": {
                "id": "envcloud",
                "kind": "other",
                "display_name": "Env Cloud",
                "api_base": "https://example.test/v1",
                "auth": {"method": "api_key", "credential_ref": reference}
            }
        });
        std::fs::write(dir.join("providers/envcloud.json"), provider.to_string())
            .expect("provider");
    };
    write_provider("env:PATH");
    let view = summary(&dir);
    assert_eq!(view["key_ref"], json!("env:PATH"));
    assert_eq!(
        (view["key_present"].clone(), view["connected"].clone()),
        (json!(true), json!(true))
    );
    write_provider("env:HUTCH_SUMMARY_MISSING_KEY");
    let missing = summary(&dir);
    assert_eq!(
        (missing["key_present"].clone(), missing["connected"].clone()),
        (json!(false), json!(false))
    );
    let _ = std::fs::remove_dir_all(&dir);
}
