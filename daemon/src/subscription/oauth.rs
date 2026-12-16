//! The token-endpoint conversations: authorization-code exchange, refresh,
//! revocation, and the discovery and JWKS reads that validation needs.
//! Every failure is classified so callers know whether to keep the tokens,
//! clear them, or ask the person to sign in again.

use crate::json::{self, Json};
use crate::provider::HttpTransport;
use crate::provider::http::{HttpRequest, HttpResponse};

use super::config::{Endpoints, RESOURCE};
use super::encoding;
use super::store::split_scopes;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The grant is gone: clear tokens and sign in again.
    SignInRequired(String),
    /// The authorization code was rejected: restart the sign-in.
    CodeRejected(String),
    /// Hutch's client configuration was refused.
    Client(String),
    /// The provider or the network failed; keep everything and retry later.
    Unavailable(String),
    /// The provider answered with something this flow cannot use.
    Invalid(String),
}

impl Failure {
    pub fn message(&self) -> &str {
        match self {
            Self::SignInRequired(text)
            | Self::CodeRejected(text)
            | Self::Client(text)
            | Self::Unavailable(text)
            | Self::Invalid(text) => text,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Grant {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub id_token: Option<String>,
    pub token_type: String,
    pub expires_in: u64,
    pub scopes: Option<Vec<String>>,
}

pub struct Discovery {
    pub jwks_uri: String,
    pub revocation_endpoint: Option<String>,
}

const TERMINAL_REFRESH: [&str; 6] = [
    "invalid_grant",
    "invalid_refresh_token",
    "token_expired",
    "refresh_token_expired",
    "refresh_token_invalidated",
    "refresh_token_reused",
];

pub fn exchange_code(
    transport: &dyn HttpTransport,
    endpoints: &Endpoints,
    client_id: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> Result<Grant, Failure> {
    let body = encoding::form(&[
        ("grant_type", "authorization_code"),
        ("client_id", client_id),
        ("code", code),
        ("code_verifier", verifier),
        ("redirect_uri", redirect_uri),
        ("resource", RESOURCE),
    ]);
    let response = post_form(transport, &endpoints.token, body)?;
    if (200..300).contains(&response.status) {
        return parse_grant(&response.body);
    }
    let code = error_code(&response.body);
    Err(match code.as_deref() {
        Some("invalid_grant") => Failure::CodeRejected(describe("code exchange", &response)),
        Some("invalid_client") => Failure::Client(describe("code exchange", &response)),
        _ if response.status >= 500 => Failure::Unavailable(describe("code exchange", &response)),
        _ => Failure::Invalid(describe("code exchange", &response)),
    })
}

pub fn refresh(
    transport: &dyn HttpTransport,
    endpoints: &Endpoints,
    client_id: &str,
    refresh_token: &str,
) -> Result<Grant, Failure> {
    let body = encoding::form(&[
        ("grant_type", "refresh_token"),
        ("client_id", client_id),
        ("refresh_token", refresh_token),
        ("resource", RESOURCE),
    ]);
    let response = post_form(transport, &endpoints.token, body)?;
    if (200..300).contains(&response.status) {
        return parse_grant(&response.body);
    }
    let code = error_code(&response.body);
    let terminal = code
        .as_deref()
        .is_some_and(|code| TERMINAL_REFRESH.contains(&code));
    Err(if terminal {
        Failure::SignInRequired(describe("refresh", &response))
    } else if code.as_deref() == Some("invalid_client") {
        Failure::Client(describe("refresh", &response))
    } else if response.status >= 500 || response.status == 429 {
        Failure::Unavailable(describe("refresh", &response))
    } else {
        Failure::Invalid(describe("refresh", &response))
    })
}

pub fn revoke(
    transport: &dyn HttpTransport,
    endpoint: &str,
    client_id: &str,
    refresh_token: &str,
) -> Result<(), Failure> {
    let body = encoding::form(&[
        ("token", refresh_token),
        ("token_type_hint", "refresh_token"),
        ("client_id", client_id),
    ]);
    let response = post_form(transport, endpoint, body)?;
    match response.status {
        200..=299 => Ok(()),
        500.. => Err(Failure::Unavailable(describe("revocation", &response))),
        _ => Err(Failure::Invalid(describe("revocation", &response))),
    }
}

pub fn discover(
    transport: &dyn HttpTransport,
    endpoints: &Endpoints,
) -> Result<Discovery, Failure> {
    let document = get_json(transport, &endpoints.discovery, "discovery")?;
    let issuer = document.get("issuer").and_then(Json::as_str);
    if issuer != Some(endpoints.issuer.as_str()) {
        return Err(Failure::Invalid(format!(
            "discovery names issuer {} instead of {}",
            issuer.unwrap_or("none"),
            endpoints.issuer
        )));
    }
    let jwks_uri = document
        .get("jwks_uri")
        .and_then(Json::as_str)
        .ok_or_else(|| Failure::Invalid("discovery has no jwks_uri".to_string()))?;
    Ok(Discovery {
        jwks_uri: jwks_uri.to_string(),
        revocation_endpoint: document
            .get("revocation_endpoint")
            .and_then(Json::as_str)
            .map(str::to_string),
    })
}

pub fn jwks(transport: &dyn HttpTransport, uri: &str) -> Result<Json, Failure> {
    get_json(transport, uri, "signing keys")
}

fn get_json(transport: &dyn HttpTransport, url: &str, what: &str) -> Result<Json, Failure> {
    let response = transport
        .send(&HttpRequest {
            method: "GET".to_string(),
            url: url.to_string(),
            headers: vec![("Accept".to_string(), "application/json".to_string())],
            body: None,
        })
        .map_err(|error| {
            Failure::Unavailable(format!("cannot read the provider's {what}: {error}"))
        })?;
    if !(200..300).contains(&response.status) {
        return Err(Failure::Unavailable(describe(what, &response)));
    }
    json::parse(&response.body)
        .map_err(|_| Failure::Invalid(format!("the provider's {what} is not JSON")))
}

fn post_form(
    transport: &dyn HttpTransport,
    url: &str,
    body: String,
) -> Result<HttpResponse, Failure> {
    transport
        .send(&HttpRequest {
            method: "POST".to_string(),
            url: url.to_string(),
            headers: vec![
                (
                    "Content-Type".to_string(),
                    "application/x-www-form-urlencoded".to_string(),
                ),
                ("Accept".to_string(), "application/json".to_string()),
            ],
            body: Some(body),
        })
        .map_err(|error| Failure::Unavailable(format!("cannot reach the sign-in server: {error}")))
}

fn parse_grant(body: &str) -> Result<Grant, Failure> {
    let value = json::parse(body)
        .map_err(|_| Failure::Invalid("the token response is not JSON".to_string()))?;
    let text = |name: &str| value.get(name).and_then(Json::as_str).map(str::to_string);
    let access_token = text("access_token")
        .filter(|token| !token.is_empty())
        .ok_or_else(|| Failure::Invalid("the token response has no access token".to_string()))?;
    Ok(Grant {
        access_token,
        refresh_token: text("refresh_token").filter(|token| !token.is_empty()),
        id_token: text("id_token").filter(|token| !token.is_empty()),
        token_type: text("token_type").unwrap_or_else(|| "Bearer".to_string()),
        expires_in: value
            .get("expires_in")
            .and_then(Json::as_u64)
            .unwrap_or(3600),
        scopes: text("scope").map(|scope| split_scopes(&scope)),
    })
}

/// The OAuth error code, never the description: descriptions are shown only
/// as provider text and never parsed for meaning.
fn error_code(body: &str) -> Option<String> {
    let value = json::parse(body).ok()?;
    match value.get("error") {
        Some(Json::String(code)) => Some(code.clone()),
        Some(object) => object
            .get("code")
            .and_then(Json::as_str)
            .map(str::to_string),
        None => None,
    }
}

fn describe(step: &str, response: &HttpResponse) -> String {
    let code = error_code(&response.body).unwrap_or_else(|| "no error code".to_string());
    format!("{step} returned HTTP {} ({code})", response.status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_are_read_from_either_shape_and_descriptions_are_never_echoed() {
        assert_eq!(
            error_code(r#"{"error":"invalid_grant"}"#).as_deref(),
            Some("invalid_grant")
        );
        assert_eq!(
            error_code(r#"{"error":{"code":"refresh_token_reused","message":"x"}}"#).as_deref(),
            Some("refresh_token_reused")
        );
        let response = HttpResponse {
            status: 400,
            body: r#"{"error":"invalid_grant","error_description":"secret-ish detail"}"#
                .to_string(),
        };
        let text = describe("refresh", &response);
        assert_eq!(text, "refresh returned HTTP 400 (invalid_grant)");
    }

    #[test]
    fn grants_need_an_access_token() {
        assert!(parse_grant(r#"{"refresh_token":"r"}"#).is_err());
        let grant = parse_grant(
            r#"{"access_token":"a","refresh_token":"r","expires_in":3600,"scope":"openid chatgpt.tokens.use.direct"}"#,
        )
        .expect("grant");
        assert_eq!(grant.scopes.expect("scopes").len(), 2);
        assert_eq!(grant.token_type, "Bearer");
    }
}
