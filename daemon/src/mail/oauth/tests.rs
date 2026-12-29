use super::super::apps::AppCredentials;
use super::super::profile;
use super::super::types::ProviderKind;
use super::flow::{authorize_url, parse_token_doc};
use crate::json::{self, Json};

#[test]
fn authorize_url_carries_pkce_state_and_least_privilege_scopes() {
    let profile = profile::oauth_profile(ProviderKind::Gmail).expect("gmail");
    let app = AppCredentials {
        client_id: "client-123".to_string(),
        client_secret: None,
    };
    let scopes = profile::requested_scopes(ProviderKind::Gmail, false);
    let url = authorize_url(
        profile,
        &app,
        &scopes,
        "http://127.0.0.1:9000/callback",
        "state-1",
        "challenge-1",
        Some("me@example.com"),
    );
    assert!(url.contains("code_challenge=challenge-1"));
    assert!(url.contains("code_challenge_method=S256"));
    assert!(url.contains("state=state-1"));
    assert!(url.contains("gmail.compose"));
    assert!(!url.contains("gmail.modify"));
    assert!(url.contains("login_hint=me%40example.com"));
}

#[test]
fn token_reply_requires_access_token_and_keeps_rotated_refresh() {
    let doc = json::parse(
        r#"{"access_token":"a","refresh_token":"r2","expires_in":120,"scope":"Mail.Read Mail.Send"}"#,
    )
    .expect("json");
    let tokens = parse_token_doc(&doc, &[]).expect("tokens");
    assert_eq!(tokens.refresh_token.as_deref(), Some("r2"));
    assert_eq!(tokens.scopes, vec!["Mail.Read", "Mail.Send"]);
    assert!(parse_token_doc(&json::parse("{}").unwrap(), &[]).is_err());
    let _ = Json::Null;
}
