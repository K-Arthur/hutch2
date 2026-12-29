mod vault_support;

use std::sync::Arc;

use hutch_daemon::vault::{
    Principal, ResolveRequest, SecretKind, SecretRef, SecretResolver, SecretSource,
};
use vault_support::{audit_path, input, open, scratch, update_value};

const SECRET_MARKER: &str = "sk-secret-marker-51c9";

#[test]
fn secret_reference_parser_covers_sources_and_rejects_malformed_inputs() {
    assert!(
        SecretRef::parse("vault:user/api")
            .expect("vault user")
            .is_vault()
    );
    assert!(
        SecretRef::parse("vault:bot/alpha/api")
            .expect("vault bot")
            .is_vault()
    );
    assert_eq!(
        SecretRef::parse("env:HOME").expect("env").canonical(),
        "env:HOME"
    );
    assert_eq!(
        SecretRef::parse("keychain:hutch/openai/bot1")
            .expect("keychain")
            .canonical(),
        "keychain:hutch/openai/bot1"
    );
    assert_eq!(
        SecretRef::parse("file:/etc/hutch/secret")
            .expect("file")
            .canonical(),
        "file:/etc/hutch/secret"
    );
    assert!(matches!(
        SecretRef::parse("external:provider/id"),
        Ok(SecretRef::External { .. })
    ));
    for bad in [
        "",
        "vault:",
        "vault:user/",
        "vault:user/UPPER",
        "vault:bot/alpha",
        "vault:root/x",
        "env:",
        "env:1BAD",
        "keychain:other/openai",
        "keychain:hutch",
        "file:relative/path",
        "file:/etc/../secret",
        "plain:value",
        "external:only",
        "vault:user/api\u{0007}",
    ] {
        assert!(
            SecretRef::parse(bad).is_err(),
            "accepted malformed ref {bad:?}"
        );
    }
    let command = SecretRef::parse("command:/usr/bin/printenv").expect_err("command");
    assert_eq!(command.code(), "vault_unsupported_reference");
}

#[test]
fn resolver_handles_vault_env_and_private_file_references() {
    let dir = scratch("resolver");
    let vault = Arc::new(open(&dir));
    vault
        .create(
            &Principal::User,
            input("api", SecretKind::ApiKey, SECRET_MARKER),
        )
        .expect("create");
    let resolver = SecretResolver::new(Arc::clone(&vault));
    let request = ResolveRequest::new("vault:user/api", Principal::User, "test");
    let resolved = resolver.resolve(&request).expect("vault resolve");
    assert_eq!(resolved.source(), SecretSource::Vault);
    assert_eq!(resolved.reference(), "vault:user/api");
    assert_eq!(
        resolved.expose(|value| value.len()).expect("expose"),
        SECRET_MARKER.len()
    );
    let debug = format!("{resolved:?}");
    assert!(!debug.contains(SECRET_MARKER), "Debug leaked the secret");
    assert!(debug.contains("<redacted>"));
    drop(resolved);
    let env_request = ResolveRequest::new("env:PATH", Principal::User, "test");
    assert!(resolver.resolve(&env_request).is_ok());
    let missing = ResolveRequest::new("env:HUTCH_VAULT_TEST_MISSING_VAR", Principal::User, "test");
    assert_eq!(
        resolver.resolve(&missing).expect_err("missing env").code(),
        "vault_not_found"
    );
    let secret_file = dir.join("credential.txt");
    std::fs::write(&secret_file, "file-secret-value\n").expect("file");
    set_mode(&secret_file, 0o600);
    let file_ref = format!("file:{}", secret_file.display());
    let file_request = ResolveRequest::new(&file_ref, Principal::User, "test");
    assert_eq!(
        resolver
            .resolve(&file_request)
            .expect("file")
            .as_str()
            .expect("utf8"),
        "file-secret-value"
    );
    set_mode(&secret_file, 0o644);
    let denied = resolver
        .resolve(&file_request)
        .expect_err("broad file permissions");
    assert_eq!(denied.code(), "vault_access_denied");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn resolver_denies_agent_env_files_and_unconfigured_sources() {
    let dir = scratch("resolver-deny");
    let vault = Arc::new(open(&dir));
    let resolver = SecretResolver::new(Arc::clone(&vault));
    let bot = Principal::Bot("alpha".to_string());
    for reference in [
        "env:PATH".to_string(),
        format!("file:{}", dir.join("x").display()),
        "keychain:hutch/openai".to_string(),
        "external:vault/api".to_string(),
    ] {
        let request = ResolveRequest::new(&reference, bot.clone(), "test");
        let error = resolver.resolve(&request).expect_err("denied");
        assert!(
            matches!(
                error.code(),
                "vault_access_denied" | "vault_unsupported_reference"
            ),
            "unexpected code {} for {reference}",
            error.code()
        );
    }
    let user_external = ResolveRequest::new("external:vault/api", Principal::User, "test");
    assert_eq!(
        resolver
            .resolve(&user_external)
            .expect_err("external")
            .code(),
        "vault_unsupported_reference"
    );
    let mut headers = Vec::new();
    vault
        .create(
            &Principal::User,
            input("api", SecretKind::ApiKey, SECRET_MARKER),
        )
        .expect("create");
    resolver
        .inject_header(
            &ResolveRequest::new("vault:user/api", Principal::User, "egress"),
            &mut headers,
            "Authorization",
            "Bearer ",
        )
        .expect("inject");
    assert_eq!(headers[0].0, "Authorization");
    assert_eq!(headers[0].1, format!("Bearer {SECRET_MARKER}"));
    let audit = std::fs::read_to_string(audit_path(&dir)).expect("audit");
    assert!(!audit.contains(SECRET_MARKER), "audit leaked the secret");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn error_messages_never_echo_secret_material() {
    let dir = scratch("errors");
    let vault = open(&dir);
    vault
        .create(
            &Principal::User,
            input("api", SecretKind::ApiKey, SECRET_MARKER),
        )
        .expect("create");
    let bot = Principal::Bot("alpha".to_string());
    let errors = [
        vault
            .resolve_value(&bot, "vault:user/api", None, "test")
            .expect_err("denied"),
        vault
            .resolve_value(&Principal::User, "vault:user/missing", None, "test")
            .expect_err("missing"),
        vault
            .update(&Principal::User, "api", update_value(""))
            .expect_err("empty"),
        vault
            .create(
                &Principal::User,
                input("api", SecretKind::ApiKey, SECRET_MARKER),
            )
            .expect_err("duplicate"),
    ];
    for error in errors {
        let text = format!("{error} {error:?}");
        assert!(
            !text.contains(SECRET_MARKER),
            "error leaked the value: {text}"
        );
        assert!(!text.is_empty());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
fn set_mode(path: &std::path::Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("mode");
}

#[cfg(not(unix))]
fn set_mode(_path: &std::path::Path, _mode: u32) {}
