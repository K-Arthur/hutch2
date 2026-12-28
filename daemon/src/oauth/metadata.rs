//! OAuth discovery documents and the checks Hutch makes on them before any
//! browser opens: protected resource metadata (RFC 9728) must name the
//! resource the user configured, authorization server metadata (RFC 8414 or
//! OpenID Connect discovery) must carry exactly the issuer it was fetched
//! for, must offer PKCE with S256, and every endpoint must be HTTPS (plain
//! HTTP only on loopback).

use crate::json::Json;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceMetadata {
    pub resource: String,
    pub authorization_servers: Vec<String>,
    pub scopes_supported: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerMetadata {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub registration_endpoint: Option<String>,
    pub revocation_endpoint: Option<String>,
    pub scopes_supported: Vec<String>,
    /// RFC 9207: the server promises an `iss` on every authorization reply.
    pub iss_parameter: bool,
}

fn strings(value: &Json, key: &str) -> Vec<String> {
    match value.get(key) {
        Some(Json::Array(items)) => items
            .iter()
            .filter_map(Json::as_str)
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

fn text(value: &Json, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Json::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// HTTPS, or HTTP to a loopback host, with no user info or fragment.
pub fn check_endpoint(label: &str, url: &str) -> Result<(), String> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| format!("{label} is not an absolute URL"))?;
    let authority = rest.split(['/', '?']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || rest.contains('#') {
        return Err(format!("{label} is malformed"));
    }
    let host = authority
        .rsplit_once(':')
        .filter(|(_, port)| port.chars().all(|c| c.is_ascii_digit()))
        .map(|(host, _)| host)
        .unwrap_or(authority);
    let loopback = matches!(host, "127.0.0.1" | "localhost" | "[::1]");
    match scheme {
        "https" => Ok(()),
        "http" if loopback => Ok(()),
        _ => Err(format!("{label} must use https")),
    }
}

fn same_resource(left: &str, right: &str) -> bool {
    left.trim_end_matches('/') == right.trim_end_matches('/')
}

pub fn parse_resource(value: &Json, expected: &str) -> Result<ResourceMetadata, String> {
    let resource = text(value, "resource")
        .ok_or_else(|| "protected resource metadata has no resource".to_string())?;
    if !same_resource(&resource, expected) {
        return Err(format!(
            "protected resource metadata is for {resource}, not {expected}"
        ));
    }
    let authorization_servers = strings(value, "authorization_servers");
    if authorization_servers.is_empty() {
        return Err("protected resource metadata names no authorization server".to_string());
    }
    for server in &authorization_servers {
        check_endpoint("authorization server", server)?;
    }
    Ok(ResourceMetadata {
        resource,
        authorization_servers,
        scopes_supported: strings(value, "scopes_supported"),
    })
}

pub fn parse_server(value: &Json, expected_issuer: &str) -> Result<ServerMetadata, String> {
    let issuer =
        text(value, "issuer").ok_or_else(|| "server metadata has no issuer".to_string())?;
    if issuer != expected_issuer {
        return Err(format!(
            "server metadata names issuer {issuer}, expected {expected_issuer}"
        ));
    }
    if !strings(value, "code_challenge_methods_supported")
        .iter()
        .any(|m| m == "S256")
    {
        return Err("the authorization server does not offer PKCE with S256".to_string());
    }
    let response_types = strings(value, "response_types_supported");
    if !response_types.is_empty() && !response_types.iter().any(|t| t == "code") {
        return Err("the authorization server does not offer the code flow".to_string());
    }
    let required = |key: &str| {
        let url = text(value, key).ok_or_else(|| format!("server metadata has no {key}"))?;
        check_endpoint(key, &url).map(|()| url)
    };
    let optional = |key: &str| match text(value, key) {
        Some(url) => check_endpoint(key, &url).map(|()| Some(url)),
        None => Ok(None),
    };
    Ok(ServerMetadata {
        authorization_endpoint: required("authorization_endpoint")?,
        token_endpoint: required("token_endpoint")?,
        registration_endpoint: optional("registration_endpoint")?,
        revocation_endpoint: optional("revocation_endpoint")?,
        scopes_supported: strings(value, "scopes_supported"),
        iss_parameter: value
            .get("authorization_response_iss_parameter_supported")
            .and_then(Json::as_bool)
            .unwrap_or(false),
        issuer,
    })
}

fn split_origin(url: &str) -> (&str, &str) {
    let after = url.find("://").map(|i| i + 3).unwrap_or(0);
    match url[after..].find('/') {
        Some(index) => url.split_at(after + index),
        None => (url, ""),
    }
}

/// Where RFC 9728 metadata may be, most specific first: with the resource's
/// path appended, then at the origin's root.
pub fn resource_metadata_urls(resource: &str) -> Vec<String> {
    let (origin, path) = split_origin(resource.split('?').next().unwrap_or(resource));
    let path = path.trim_end_matches('/');
    let root = format!("{origin}/.well-known/oauth-protected-resource");
    if path.is_empty() {
        vec![root]
    } else {
        vec![format!("{root}{path}"), root]
    }
}

/// Where an issuer's metadata may be: RFC 8414 (path inserted after the
/// well-known prefix), then both OpenID Connect discovery forms.
pub fn server_metadata_urls(issuer: &str) -> Vec<String> {
    let (origin, path) = split_origin(issuer);
    let path = path.trim_end_matches('/');
    if path.is_empty() {
        vec![
            format!("{origin}/.well-known/oauth-authorization-server"),
            format!("{origin}/.well-known/openid-configuration"),
        ]
    } else {
        vec![
            format!("{origin}/.well-known/oauth-authorization-server{path}"),
            format!("{origin}/.well-known/openid-configuration{path}"),
            format!("{origin}{path}/.well-known/openid-configuration"),
        ]
    }
}

/// `resource_metadata` and `scope` from a `WWW-Authenticate: Bearer` header.
pub fn bearer_challenge(header: &str) -> (Option<String>, Option<String>) {
    let Some(rest) = header
        .trim()
        .strip_prefix("Bearer")
        .or_else(|| header.trim().strip_prefix("bearer"))
    else {
        return (None, None);
    };
    let mut metadata = None;
    let mut scope = None;
    for part in split_params(rest) {
        let Some((key, value)) = part.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"').to_string();
        match key.trim() {
            "resource_metadata" => metadata = Some(value),
            "scope" => scope = Some(value),
            _ => {}
        }
    }
    (metadata, scope)
}

/// Split auth-params on commas that are not inside quotes.
fn split_params(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                current.push(c);
            }
            ',' if !quoted => parts.push(std::mem::take(&mut current)),
            _ => current.push(c),
        }
    }
    parts.push(current);
    parts
}

#[cfg(test)]
#[path = "metadata_tests.rs"]
mod tests;
