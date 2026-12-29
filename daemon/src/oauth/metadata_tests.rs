//! The documents here are shaped after the examples in RFC 9728 §3.2 and
//! RFC 8414 §3.2; they test parsing and refusal rules, not a provider.

use super::*;
use crate::json;

fn server_doc(extra: &str) -> Json {
    json::parse(&format!(
        r#"{{"issuer":"https://auth.example.com",
            "authorization_endpoint":"https://auth.example.com/authorize",
            "token_endpoint":"https://auth.example.com/token",
            "registration_endpoint":"https://auth.example.com/register",
            "response_types_supported":["code"],
            "code_challenge_methods_supported":["S256"]{extra}}}"#
    ))
    .unwrap()
}

#[test]
fn server_metadata_must_match_the_issuer_and_offer_s256() {
    let parsed = parse_server(&server_doc(""), "https://auth.example.com").unwrap();
    assert_eq!(parsed.token_endpoint, "https://auth.example.com/token");
    assert!(!parsed.iss_parameter);
    let mixed = parse_server(&server_doc(""), "https://other.example.com").unwrap_err();
    assert!(mixed.contains("expected https://other.example.com"));
    let plain = json::parse(
        r#"{"issuer":"https://a.example","authorization_endpoint":"https://a.example/x",
            "token_endpoint":"https://a.example/t","code_challenge_methods_supported":["plain"]}"#,
    )
    .unwrap();
    assert!(
        parse_server(&plain, "https://a.example")
            .unwrap_err()
            .contains("S256")
    );
    let with_iss = server_doc(r#","authorization_response_iss_parameter_supported":true"#);
    assert!(
        parse_server(&with_iss, "https://auth.example.com")
            .unwrap()
            .iss_parameter
    );
}

#[test]
fn endpoints_must_be_https_except_on_loopback() {
    assert!(check_endpoint("x", "https://a.example/t").is_ok());
    assert!(check_endpoint("x", "http://127.0.0.1:8080/t").is_ok());
    assert!(check_endpoint("x", "http://a.example/t").is_err());
    assert!(check_endpoint("x", "https://user@a.example/t").is_err());
    assert!(check_endpoint("x", "javascript:alert(1)").is_err());
    let doc = server_doc(r#","revocation_endpoint":"http://auth.example.com/revoke""#);
    assert!(parse_server(&doc, "https://auth.example.com").is_err());
}

#[test]
fn resource_metadata_must_name_the_configured_resource() {
    let doc = json::parse(
        r#"{"resource":"https://mcp.example.com/mcp",
            "authorization_servers":["https://auth.example.com"],
            "scopes_supported":["files:read"]}"#,
    )
    .unwrap();
    let parsed = parse_resource(&doc, "https://mcp.example.com/mcp/").unwrap();
    assert_eq!(
        parsed.authorization_servers,
        vec!["https://auth.example.com"]
    );
    assert!(parse_resource(&doc, "https://evil.example.com/mcp").is_err());
}

#[test]
fn well_known_locations_follow_the_rfcs() {
    assert_eq!(
        resource_metadata_urls("https://mcp.example.com/v1/mcp?x=1"),
        vec![
            "https://mcp.example.com/.well-known/oauth-protected-resource/v1/mcp",
            "https://mcp.example.com/.well-known/oauth-protected-resource",
        ]
    );
    assert_eq!(
        server_metadata_urls("https://auth.example.com/tenant1"),
        vec![
            "https://auth.example.com/.well-known/oauth-authorization-server/tenant1",
            "https://auth.example.com/.well-known/openid-configuration/tenant1",
            "https://auth.example.com/tenant1/.well-known/openid-configuration",
        ]
    );
    assert_eq!(server_metadata_urls("https://auth.example.com").len(), 2);
}

#[test]
fn reads_the_bearer_challenge() {
    let header = r#"Bearer error="invalid_token", resource_metadata="https://mcp.example.com/.well-known/oauth-protected-resource", scope="files:read files:write""#;
    let (metadata, scope) = bearer_challenge(header);
    assert_eq!(
        metadata.as_deref(),
        Some("https://mcp.example.com/.well-known/oauth-protected-resource")
    );
    assert_eq!(scope.as_deref(), Some("files:read files:write"));
    assert_eq!(bearer_challenge("Basic realm=x"), (None, None));
}
