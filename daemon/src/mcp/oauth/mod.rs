//! Signing in to a remote MCP server with OAuth 2.1, as the MCP
//! authorization spec describes: discovery from the server's challenge,
//! dynamic client registration when offered (or the config's
//! `oauth_client_id`), a loopback redirect, PKCE S256, a single-use `state`,
//! the `resource` indicator on every request, an `iss` check against mix-up,
//! then tokens into the credential store. Nothing is marked signed in until
//! the token endpoint answers; the server still needs a check to be `ready`.

pub mod discover;
pub mod fetch;
pub mod tokens;

use std::collections::HashMap;
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::json::Json;
use crate::oauth::listener::{self, CALLBACK_PATH, Stop};
use crate::oauth::pkce;
use crate::provider::credentials::CredentialStore;
use crate::subscription::encoding::{form, random_token};

use super::config::{McpServerConfig, load_server};
use super::registry::McpRegistry;
use discover::Discovery;
use tokens::Meta;

const WAIT: Duration = Duration::from_secs(600);

struct Flow {
    server: String,
    status: &'static str,
    error: Option<String>,
    cancel: Arc<AtomicBool>,
}

fn flows() -> &'static Mutex<HashMap<String, Flow>> {
    static FLOWS: OnceLock<Mutex<HashMap<String, Flow>>> = OnceLock::new();
    FLOWS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn set_status(id: &str, status: &'static str, error: Option<String>) {
    let mut map = flows().lock().unwrap_or_else(|p| p.into_inner());
    if let Some(flow) = map.get_mut(id) {
        flow.status = status;
        flow.error = error;
    }
}

struct Pending {
    id: String,
    config: McpServerConfig,
    oauth_ref: String,
    discovery: Discovery,
    client_id: String,
    verifier: String,
    state: String,
    redirect: String,
    listener: TcpListener,
}

/// Begin a sign-in. Returns the address to open in the browser; the wait for
/// the reply runs in the background and is read with `status`.
pub fn start(registry: &Arc<McpRegistry>, name: &str) -> Result<Json, String> {
    let config = load_server(registry.app_data(), name)?
        .ok_or_else(|| format!("unknown MCP server {name}"))?;
    let oauth_ref = config
        .oauth_ref
        .clone()
        .filter(|_| config.is_http())
        .ok_or_else(|| format!("MCP server {name} has no oauth_ref to sign in with"))?;
    let url = config.url.clone().unwrap_or_default();
    let discovery = discover::discover(&url, config.allow_private_network)?;
    let listener = listener::bind(None)?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://127.0.0.1:{port}{CALLBACK_PATH}");
    let client_id = client_id(&config, &discovery, &redirect)?;
    let pkce = pkce::generate()?;
    let pending = Pending {
        id: random_token(16)?,
        state: random_token(24)?,
        verifier: pkce.verifier,
        config,
        oauth_ref,
        discovery,
        client_id,
        redirect,
        listener,
    };
    let address = authorization_url(&pending, &pkce.challenge);
    let cancel = Arc::new(AtomicBool::new(false));
    flows().lock().unwrap_or_else(|p| p.into_inner()).insert(
        pending.id.clone(),
        Flow {
            server: name.to_string(),
            status: "waiting",
            error: None,
            cancel: Arc::clone(&cancel),
        },
    );
    let id = pending.id.clone();
    let registry = Arc::clone(registry);
    std::thread::spawn(move || finish(&registry, pending, &cancel));
    Ok(Json::object(vec![
        ("flow", Json::string(&id)),
        ("authorization_url", Json::string(&address)),
        ("expires_in", Json::from(WAIT.as_secs())),
    ]))
}

fn client_id(
    config: &McpServerConfig,
    discovery: &Discovery,
    redirect: &str,
) -> Result<String, String> {
    if let Some(id) = &config.oauth_client_id {
        return Ok(id.clone());
    }
    let endpoint = discovery.server.registration_endpoint.as_ref().ok_or_else(|| {
        "this server's sign-in needs a client id (set oauth_client_id); it offers no registration"
            .to_string()
    })?;
    let request = Json::object(vec![
        ("client_name", Json::string("Hutch")),
        ("redirect_uris", Json::Array(vec![Json::string(redirect)])),
        (
            "grant_types",
            Json::Array(vec![
                Json::string("authorization_code"),
                Json::string("refresh_token"),
            ]),
        ),
        ("response_types", Json::Array(vec![Json::string("code")])),
        ("token_endpoint_auth_method", Json::string("none")),
    ]);
    let reply = fetch::post_json(endpoint, &request, config.allow_private_network)?;
    if !(200..300).contains(&reply.status) {
        return Err(format!(
            "client registration answered HTTP {}",
            reply.status
        ));
    }
    reply
        .json
        .get("client_id")
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| "client registration returned no client_id".to_string())
}

fn authorization_url(pending: &Pending, challenge: &str) -> String {
    let scope = pending.discovery.scopes.join(" ");
    let mut fields = vec![
        ("response_type", "code"),
        ("client_id", pending.client_id.as_str()),
        ("redirect_uri", pending.redirect.as_str()),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("state", pending.state.as_str()),
        ("resource", pending.discovery.resource.as_str()),
    ];
    if !scope.is_empty() {
        fields.push(("scope", scope.as_str()));
    }
    let endpoint = &pending.discovery.server.authorization_endpoint;
    let joiner = if endpoint.contains('?') { '&' } else { '?' };
    format!("{endpoint}{joiner}{}", form(&fields))
}

/// RFC 9207: when the server promises `iss`, it must be there and match;
/// when it sends one unasked, it must still match.
pub fn issuer_ok(expected: &str, promised: bool, received: Option<&str>) -> bool {
    match received {
        Some(iss) => iss == expected,
        None => !promised,
    }
}

fn finish(registry: &McpRegistry, pending: Pending, cancel: &AtomicBool) {
    let deadline = Instant::now() + WAIT;
    let reply = match listener::wait_for_reply(&pending.listener, &pending.state, deadline, cancel)
    {
        Ok(reply) => reply,
        Err(stop) => {
            let (status, error) = match stop {
                Stop::Cancelled => ("cancelled", None),
                Stop::Expired => ("expired", None),
                Stop::Denied(reason) => ("failed", Some(format!("sign-in was declined: {reason}"))),
                Stop::Unavailable(reason) => ("failed", Some(reason)),
            };
            return set_status(&pending.id, status, error);
        }
    };
    let server = &pending.discovery.server;
    if !issuer_ok(&server.issuer, server.iss_parameter, reply.iss.as_deref()) {
        let error = "the sign-in reply came from a different issuer; refused".to_string();
        return set_status(&pending.id, "failed", Some(error));
    }
    set_status(&pending.id, "exchanging", None);
    match exchange_and_store(registry, &pending, &reply.code) {
        Ok(()) => set_status(&pending.id, "signed_in", None),
        Err(error) => set_status(&pending.id, "failed", Some(error)),
    }
}

fn exchange_and_store(registry: &McpRegistry, pending: &Pending, code: &str) -> Result<(), String> {
    let mut meta = Meta {
        issuer: pending.discovery.server.issuer.clone(),
        token_endpoint: pending.discovery.server.token_endpoint.clone(),
        revocation_endpoint: pending.discovery.server.revocation_endpoint.clone(),
        client_id: pending.client_id.clone(),
        resource: pending.discovery.resource.clone(),
        scope: Some(pending.discovery.scopes.join(" ")).filter(|s| !s.is_empty()),
        expires_at: None,
        allow_private: pending.config.allow_private_network,
    };
    let tokens = tokens::exchange(&meta, code, &pending.verifier, &pending.redirect)?;
    let credentials = registry.credential_store();
    let name = &pending.config.name;
    tokens::store(
        credentials.as_ref(),
        registry.app_data(),
        name,
        &pending.oauth_ref,
        &mut meta,
        &tokens,
    )?;
    registry.close_server(name)
}

pub fn status(id: &str) -> Option<Json> {
    let map = flows().lock().unwrap_or_else(|p| p.into_inner());
    map.get(id).map(|flow| {
        Json::object(vec![
            ("flow", Json::string(id)),
            ("server", Json::string(&flow.server)),
            ("status", Json::string(flow.status)),
            ("error", Json::from(flow.error.clone())),
        ])
    })
}

pub fn cancel(id: &str) -> bool {
    let map = flows().lock().unwrap_or_else(|p| p.into_inner());
    match map.get(id) {
        Some(flow) => {
            flow.cancel.store(true, Ordering::SeqCst);
            true
        }
        None => false,
    }
}

/// Sign out: revoke the tokens where the server offers revocation, then
/// remove them and the sign-in state. Reports what revocation did.
pub fn disconnect(registry: &McpRegistry, name: &str) -> Result<Json, String> {
    let config = load_server(registry.app_data(), name)?
        .ok_or_else(|| format!("unknown MCP server {name}"))?;
    let oauth_ref = config
        .oauth_ref
        .clone()
        .ok_or_else(|| format!("MCP server {name} has no sign-in to remove"))?;
    registry.close_server(name)?;
    let credentials = registry.credential_store();
    let revoked = match tokens::load_meta(registry.app_data(), name)? {
        Some(meta) => revoke_all(credentials.as_ref(), &meta, &oauth_ref),
        None => "not_offered".to_string(),
    };
    credentials.mcp_credential_remove(&oauth_ref)?;
    credentials.mcp_credential_remove(&tokens::refresh_ref(&oauth_ref))?;
    tokens::remove_meta(registry.app_data(), name)?;
    Ok(Json::object(vec![
        ("name", Json::string(name)),
        ("signed_out", Json::from(true)),
        ("revocation", Json::string(revoked)),
    ]))
}

fn revoke_all(credentials: &dyn CredentialStore, meta: &Meta, oauth_ref: &str) -> String {
    let refresh = credentials
        .mcp_credential_resolve(&tokens::refresh_ref(oauth_ref))
        .ok();
    let access = credentials.mcp_credential_resolve(oauth_ref).ok();
    let mut outcome = "not_offered".to_string();
    for (token, hint) in [(refresh, "refresh_token"), (access, "access_token")] {
        let Some(token) = token else { continue };
        outcome = match tokens::revoke(meta, &token, hint) {
            Ok(true) => "revoked".to_string(),
            Ok(false) => "not_offered".to_string(),
            Err(error) => format!("failed: {error}"),
        };
        if outcome != "revoked" {
            break;
        }
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_issuer_check_follows_rfc_9207() {
        assert!(issuer_ok("https://a", true, Some("https://a")));
        assert!(!issuer_ok("https://a", true, None));
        assert!(!issuer_ok("https://a", false, Some("https://evil")));
        assert!(issuer_ok("https://a", false, None));
    }
}
