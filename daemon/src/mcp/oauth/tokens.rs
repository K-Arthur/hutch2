//! Tokens for a signed-in server. The access token is stored under the
//! server's `oauth_ref` and the refresh token under `<oauth_ref>.refresh`, both
//! in the credential store; the non-secret facts needed to refresh or revoke
//! them (endpoints, client id, resource, expiry) sit in
//! `<app-data>/mcp/oauth/<name>.json`. Every token request carries the RFC
//! 8707 `resource`, so a token is only ever asked for this server.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::json::{self, Json};
use crate::provider::credentials::CredentialStore;
use crate::subscription::encoding::form;

use super::fetch;

/// Refresh this many seconds before the server says a token expires.
const EARLY: u64 = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    pub issuer: String,
    pub token_endpoint: String,
    pub revocation_endpoint: Option<String>,
    pub client_id: String,
    pub resource: String,
    pub scope: Option<String>,
    pub expires_at: Option<u64>,
    pub allow_private: bool,
}

#[derive(Debug, PartialEq)]
pub struct Tokens {
    pub access: String,
    pub refresh: Option<String>,
    pub expires_in: Option<u64>,
    pub scope: Option<String>,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn meta_path(app_data: &Path, name: &str) -> PathBuf {
    app_data
        .join("mcp")
        .join("oauth")
        .join(format!("{name}.json"))
}

pub fn refresh_ref(oauth_ref: &str) -> String {
    format!("{oauth_ref}.refresh")
}

pub fn load_meta(app_data: &Path, name: &str) -> Result<Option<Meta>, String> {
    let text = match std::fs::read_to_string(meta_path(app_data, name)) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read sign-in state for {name}: {error}")),
    };
    let value = json::parse(&text).map_err(|e| format!("sign-in state for {name}: {e}"))?;
    let text = |key: &str| value.get(key).and_then(Json::as_str).map(str::to_string);
    let required = |key: &str| text(key).ok_or_else(|| format!("sign-in state lacks {key}"));
    Ok(Some(Meta {
        issuer: required("issuer")?,
        token_endpoint: required("token_endpoint")?,
        revocation_endpoint: text("revocation_endpoint"),
        client_id: required("client_id")?,
        resource: required("resource")?,
        scope: text("scope"),
        expires_at: value.get("expires_at").and_then(Json::as_u64),
        allow_private: value
            .get("allow_private")
            .and_then(Json::as_bool)
            .unwrap_or(false),
    }))
}

pub fn save_meta(app_data: &Path, name: &str, meta: &Meta) -> Result<(), String> {
    let value = Json::object(vec![
        ("issuer", Json::string(&meta.issuer)),
        ("token_endpoint", Json::string(&meta.token_endpoint)),
        (
            "revocation_endpoint",
            Json::from(meta.revocation_endpoint.clone()),
        ),
        ("client_id", Json::string(&meta.client_id)),
        ("resource", Json::string(&meta.resource)),
        ("scope", Json::from(meta.scope.clone())),
        (
            "expires_at",
            meta.expires_at.map(Json::from).unwrap_or(Json::Null),
        ),
        ("allow_private", Json::from(meta.allow_private)),
    ]);
    crate::supervisor::paths::write_atomic(&meta_path(app_data, name), &value.to_string())
        .map_err(|error| format!("cannot save sign-in state for {name}: {error}"))
}

pub fn remove_meta(app_data: &Path, name: &str) -> Result<(), String> {
    match std::fs::remove_file(meta_path(app_data, name)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot remove sign-in state for {name}: {error}")),
    }
}

/// Read a token endpoint's answer. Errors keep the server's error code but
/// never its body, which may echo what was sent.
pub fn parse_reply(status: u16, body: &Json) -> Result<Tokens, String> {
    if !(200..300).contains(&status) {
        let code = body
            .get("error")
            .and_then(Json::as_str)
            .unwrap_or("unknown_error");
        return Err(format!("token request refused ({status} {code})"));
    }
    let access = body
        .get("access_token")
        .and_then(Json::as_str)
        .filter(|token| !token.is_empty())
        .ok_or_else(|| "the token reply has no access token".to_string())?;
    let kind = body.get("token_type").and_then(Json::as_str).unwrap_or("");
    if !kind.eq_ignore_ascii_case("bearer") {
        return Err(format!("unsupported token type {kind:?}"));
    }
    Ok(Tokens {
        access: access.to_string(),
        refresh: body
            .get("refresh_token")
            .and_then(Json::as_str)
            .map(str::to_string),
        expires_in: body.get("expires_in").and_then(Json::as_u64),
        scope: body.get("scope").and_then(Json::as_str).map(str::to_string),
    })
}

pub fn exchange(meta: &Meta, code: &str, verifier: &str, redirect: &str) -> Result<Tokens, String> {
    let body = form(&[
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect),
        ("client_id", &meta.client_id),
        ("code_verifier", verifier),
        ("resource", &meta.resource),
    ]);
    let reply = fetch::post_form(&meta.token_endpoint, &body, meta.allow_private)?;
    parse_reply(reply.status, &reply.json)
}

pub fn refresh(meta: &Meta, refresh_token: &str) -> Result<Tokens, String> {
    let mut fields = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", meta.client_id.as_str()),
        ("resource", meta.resource.as_str()),
    ];
    if let Some(scope) = &meta.scope {
        fields.push(("scope", scope.as_str()));
    }
    let reply = fetch::post_form(&meta.token_endpoint, &form(&fields), meta.allow_private)?;
    parse_reply(reply.status, &reply.json)
}

/// RFC 7009. `Ok(false)` when the server has no revocation endpoint.
pub fn revoke(meta: &Meta, token: &str, hint: &str) -> Result<bool, String> {
    let Some(endpoint) = &meta.revocation_endpoint else {
        return Ok(false);
    };
    let body = form(&[
        ("token", token),
        ("token_type_hint", hint),
        ("client_id", &meta.client_id),
    ]);
    let reply = fetch::post_form(endpoint, &body, meta.allow_private)?;
    if (200..300).contains(&reply.status) {
        Ok(true)
    } else {
        Err(format!("revocation answered HTTP {}", reply.status))
    }
}

/// Store a token reply. A reply without a refresh token keeps the old one,
/// as RFC 6749 §6 allows the server to.
pub fn store(
    credentials: &dyn CredentialStore,
    app_data: &Path,
    name: &str,
    oauth_ref: &str,
    meta: &mut Meta,
    tokens: &Tokens,
) -> Result<(), String> {
    credentials.mcp_credential_store(oauth_ref, &tokens.access)?;
    if let Some(refresh) = &tokens.refresh {
        credentials.mcp_credential_store(&refresh_ref(oauth_ref), refresh)?;
    }
    meta.expires_at = tokens.expires_in.map(|seconds| now() + seconds);
    if tokens.scope.is_some() {
        meta.scope = tokens.scope.clone();
    }
    save_meta(app_data, name, meta)
}

/// The access token to send, refreshed first when it is about to expire.
/// `Ok(None)` for a server Hutch did not sign in itself (a static token).
/// A refresh the server rejects as `invalid_grant` removes the access token,
/// so the server shows `needs_sign_in`; a network failure leaves it in place.
pub fn fresh_access_token(
    credentials: &dyn CredentialStore,
    app_data: &Path,
    name: &str,
    oauth_ref: &str,
) -> Result<Option<String>, String> {
    let Some(mut meta) = load_meta(app_data, name)? else {
        return Ok(None);
    };
    let due = meta.expires_at.is_some_and(|at| now() + EARLY >= at);
    if !due {
        return credentials.mcp_credential_resolve(oauth_ref).map(Some);
    }
    let refresh_token = credentials
        .mcp_credential_resolve(&refresh_ref(oauth_ref))
        .map_err(|_| format!("MCP server {name} needs sign-in again"))?;
    match refresh(&meta, &refresh_token) {
        Ok(tokens) => {
            store(credentials, app_data, name, oauth_ref, &mut meta, &tokens)?;
            Ok(Some(tokens.access))
        }
        Err(error) if error.contains("invalid_grant") => {
            let _ = credentials.mcp_credential_remove(oauth_ref);
            Err(format!("MCP server {name} needs sign-in again: {error}"))
        }
        Err(error) => Err(format!(
            "MCP server {name} could not refresh its sign-in: {error}"
        )),
    }
}

#[cfg(test)]
#[path = "tokens_tests.rs"]
mod tests;
