use super::*;
use crate::provider::credentials::SystemCredentials;

fn meta() -> Meta {
    Meta {
        issuer: "https://auth.example.com".into(),
        token_endpoint: "https://auth.example.com/token".into(),
        revocation_endpoint: None,
        client_id: "client-1".into(),
        resource: "https://mcp.example.com/mcp".into(),
        scope: Some("files:read".into()),
        expires_at: None,
        allow_private: false,
    }
}

fn dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hutch-tokens-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn token_replies_need_a_bearer_access_token() {
    let ok = json::parse(
        r#"{"access_token":"a1","token_type":"Bearer","refresh_token":"r1","expires_in":3600}"#,
    )
    .unwrap();
    let tokens = parse_reply(200, &ok).unwrap();
    assert_eq!(tokens.access, "a1");
    assert_eq!(tokens.refresh.as_deref(), Some("r1"));
    let mac = json::parse(r#"{"access_token":"a1","token_type":"mac"}"#).unwrap();
    assert!(parse_reply(200, &mac).is_err());
    let refused = json::parse(r#"{"error":"invalid_grant","echo":"code=secret"}"#).unwrap();
    let error = parse_reply(400, &refused).unwrap_err();
    assert_eq!(error, "token request refused (400 invalid_grant)");
}

#[test]
fn stored_tokens_split_between_the_store_and_the_meta_file() {
    let app = dir("store");
    let credentials = SystemCredentials::file_store(&app);
    let mut state = meta();
    let tokens = Tokens {
        access: "a1".into(),
        refresh: Some("r1".into()),
        expires_in: Some(3600),
        scope: None,
    };
    store(
        &credentials,
        &app,
        "files",
        "keychain:hutch/mcp/files.token",
        &mut state,
        &tokens,
    )
    .unwrap();
    let loaded = load_meta(&app, "files").unwrap().unwrap();
    assert!(loaded.expires_at.unwrap() > now());
    let text = std::fs::read_to_string(meta_path(&app, "files")).unwrap();
    assert!(
        !text.contains("a1") && !text.contains("r1"),
        "meta holds no tokens"
    );
    let fresh = fresh_access_token(
        &credentials,
        &app,
        "files",
        "keychain:hutch/mcp/files.token",
    )
    .unwrap();
    assert_eq!(fresh.as_deref(), Some("a1"));
    let refresh = credentials
        .mcp_credential_resolve("keychain:hutch/mcp/files.token.refresh")
        .unwrap();
    assert_eq!(refresh, "r1");
}

#[test]
fn an_expired_token_without_a_refresh_token_needs_sign_in() {
    let app = dir("expired");
    let credentials = SystemCredentials::file_store(&app);
    let mut state = meta();
    state.expires_at = Some(1);
    save_meta(&app, "files", &state).unwrap();
    let error =
        fresh_access_token(&credentials, &app, "files", "keychain:hutch/mcp/x.token").unwrap_err();
    assert!(error.contains("needs sign-in again"), "{error}");
    assert_eq!(
        fresh_access_token(&credentials, &app, "other", "keychain:hutch/mcp/y.token").unwrap(),
        None,
        "a server Hutch did not sign in keeps its static token"
    );
}
