//! From a server URL to the authorization server Hutch may send the user to:
//! probe the server without credentials for its `WWW-Authenticate` challenge
//! (MCP authorization, RFC 9728 §5.1), fall back to the well-known locations,
//! then fetch and check the authorization server's metadata.

use crate::json::Json;
use crate::oauth::metadata::{
    ResourceMetadata, ServerMetadata, bearer_challenge, check_endpoint, parse_resource,
    parse_server, resource_metadata_urls, server_metadata_urls,
};

use super::fetch;

#[derive(Clone, Debug)]
pub struct Discovery {
    /// The RFC 8707 resource indicator: the server URL without its query.
    pub resource: String,
    pub server: ServerMetadata,
    pub scopes: Vec<String>,
}

pub fn resource_for(url: &str) -> String {
    url.split(['?', '#']).next().unwrap_or(url).to_string()
}

pub fn discover(url: &str, allow_private: bool) -> Result<Discovery, String> {
    let resource = resource_for(url);
    let (hinted, challenge_scope) = probe(url, allow_private);
    let metadata = protected_resource(&resource, hinted, allow_private)?;
    let issuer = metadata.authorization_servers[0].clone();
    let server = authorization_server(&issuer, allow_private)?;
    let scopes = match challenge_scope {
        Some(scope) => scope.split_whitespace().map(str::to_string).collect(),
        None => metadata.scopes_supported.clone(),
    };
    Ok(Discovery {
        resource,
        server,
        scopes,
    })
}

/// An unauthenticated `initialize`; a 401 carries the metadata location.
fn probe(url: &str, allow_private: bool) -> (Option<String>, Option<String>) {
    let body = Json::object(vec![
        ("jsonrpc", Json::string("2.0")),
        ("id", Json::from(0)),
        ("method", Json::string("initialize")),
    ]);
    let headers = [
        ("Content-Type", "application/json"),
        ("Accept", "application/json, text/event-stream"),
    ];
    match fetch::send(
        "POST",
        url,
        &headers,
        Some(&body.to_string()),
        allow_private,
    ) {
        Ok(reply) if reply.status == 401 => reply
            .header("WWW-Authenticate")
            .map(bearer_challenge)
            .unwrap_or((None, None)),
        _ => (None, None),
    }
}

fn protected_resource(
    resource: &str,
    hinted: Option<String>,
    allow_private: bool,
) -> Result<ResourceMetadata, String> {
    let mut candidates = Vec::new();
    if let Some(url) = hinted {
        check_endpoint("resource_metadata", &url)?;
        candidates.push(url);
    }
    candidates.extend(resource_metadata_urls(resource));
    let mut last = "no protected resource metadata found".to_string();
    for url in candidates {
        match fetch::get_json(&url, allow_private) {
            Ok(reply) if reply.status == 200 && reply.json.as_object().is_some() => {
                return parse_resource(&reply.json, resource);
            }
            Ok(reply) => {
                last = format!(
                    "{url} answered HTTP {} without a JSON document",
                    reply.status
                )
            }
            Err(error) => last = error,
        }
    }
    Err(format!(
        "this server does not publish OAuth metadata ({last})"
    ))
}

fn authorization_server(issuer: &str, allow_private: bool) -> Result<ServerMetadata, String> {
    let mut last = String::new();
    for url in server_metadata_urls(issuer) {
        match fetch::get_json(&url, allow_private) {
            Ok(reply) if reply.status == 200 && reply.json.as_object().is_some() => {
                return parse_server(&reply.json, issuer);
            }
            Ok(reply) => {
                last = format!(
                    "{url} answered HTTP {} without a JSON document",
                    reply.status
                )
            }
            Err(error) => last = error,
        }
    }
    Err(format!("authorization server metadata not found ({last})"))
}
