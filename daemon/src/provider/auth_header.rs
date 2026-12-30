//! Shared authentication and provider-scoped request headers.
//!
//! Auth headers are derived from the resolved protocol and provider definition,
//! so every request path (models list, chat, Responses, proxy) sends the same
//! credential style for a provider. Secrets never enter headers other than
//! their provider-defined credential header.

use super::definition::{self, ProviderProtocol};
use super::types::{AuthMethod, ProviderInfo};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthStyle {
    Bearer,
    XApiKey,
    GoogleApiKey,
    None,
}

/// Credential header style for a provider's protocol/definition.
pub fn auth_style(provider: &ProviderInfo) -> AuthStyle {
    if provider.auth.method == AuthMethod::None {
        return AuthStyle::None;
    }
    let protocol = definition::for_provider(provider).protocol;
    match protocol {
        ProviderProtocol::AnthropicMessages
        | ProviderProtocol::AnthropicCompatible
        | ProviderProtocol::VertexAnthropic => AuthStyle::XApiKey,
        ProviderProtocol::GeminiNative => AuthStyle::GoogleApiKey,
        _ => AuthStyle::Bearer,
    }
}

/// Build credential and provider-scoped headers for one request. Empty secret
/// with an API-key provider is omitted rather than sent as an empty token.
pub fn headers(
    provider: &ProviderInfo,
    secret: Option<&str>,
    include_accept: bool,
) -> Result<Vec<(String, String)>, String> {
    let mut headers = Vec::new();
    if include_accept {
        headers.push(("Accept".to_string(), "application/json".to_string()));
    }
    let definition = definition::for_provider(provider);
    if let Some(secret) = secret.filter(|value| !value.is_empty()) {
        match auth_style(provider) {
            AuthStyle::Bearer => {
                headers.push(("Authorization".to_string(), format!("Bearer {secret}")))
            }
            AuthStyle::XApiKey => {
                headers.push(("x-api-key".to_string(), secret.to_string()));
                let version = provider.api_version.as_deref().unwrap_or("2023-06-01");
                headers.push(("anthropic-version".to_string(), version.to_string()));
            }
            AuthStyle::GoogleApiKey => {
                headers.push(("x-goog-api-key".to_string(), secret.to_string()))
            }
            AuthStyle::None => {}
        }
    }
    if let Some(org) = provider.organization.as_deref() {
        let name = definition
            .organization_header
            .as_deref()
            .unwrap_or("OpenAI-Organization");
        headers.push((name.to_string(), org.to_string()));
    }
    if let Some(project) = provider.project.as_deref() {
        let name = definition
            .project_header
            .as_deref()
            .unwrap_or("OpenAI-Project");
        headers.push((name.to_string(), project.to_string()));
    }
    if let Some(version) = provider.api_version.as_deref()
        && !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("anthropic-version"))
    {
        headers.push(("api-version".to_string(), version.to_string()));
    }
    for (name, value) in &provider.headers {
        validate_custom_header(name, value)?;
        headers.push((name.clone(), value.clone()));
    }
    Ok(headers)
}

/// Validate optional provider-scoped identifiers before they can reach headers.
pub fn validate_header_value(kind: &str, value: &str) -> Result<(), String> {
    if value.is_empty() || value.len() > 256 {
        return Err(format!("provider {kind} must be 1-256 bytes"));
    }
    if value
        .chars()
        .any(|ch| ch.is_control() || ch == '\r' || ch == '\n')
    {
        return Err(format!("provider {kind} contains a control character"));
    }
    Ok(())
}

/// Validate a non-secret custom provider header. Credential headers cannot be
/// overridden here; they come only from the credential store.
pub fn validate_custom_header(name: &str, value: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 128 || value.len() > 4096 {
        return Err("provider header name or value is too long or empty".to_string());
    }
    if !name
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(format!("provider header name {name:?} is malformed"));
    }
    if matches!(
        name.to_ascii_lowercase().as_str(),
        "authorization" | "x-api-key" | "x-goog-api-key" | "anthropic-version"
    ) {
        return Err(format!(
            "provider header {name:?} is reserved for credentials"
        ));
    }
    if value
        .chars()
        .any(|ch| ch.is_control() || ch == '\r' || ch == '\n')
    {
        return Err(format!(
            "provider header {name:?} contains a control character"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::types::{ProviderAuth, ProviderKind};

    fn provider(id: &str, protocol: &str, method: AuthMethod) -> ProviderInfo {
        ProviderInfo {
            id: id.to_string(),
            kind: ProviderKind::Other,
            display_name: id.to_string(),
            api_base: "https://example.test/v1".to_string(),
            auth: ProviderAuth {
                method,
                credential_ref: "env:KEY".to_string(),
            },
            protocol: Some(protocol.to_string()),
            ..Default::default()
        }
    }

    #[test]
    fn auth_headers_follow_protocol_and_never_duplicate_secrets() {
        let openai = provider("openai", "openai_chat_completions", AuthMethod::ApiKey);
        let sent = headers(&openai, Some("sk-test"), true).expect("headers");
        assert!(sent.contains(&("Authorization".to_string(), "Bearer sk-test".to_string())));
        let anthropic = provider("anthropic", "anthropic_messages", AuthMethod::ApiKey);
        let sent = headers(&anthropic, Some("sk-ant"), false).expect("headers");
        assert!(sent.contains(&("x-api-key".to_string(), "sk-ant".to_string())));
        assert!(sent.iter().any(|(name, _)| name == "anthropic-version"));
        assert!(!sent.iter().any(|(name, _)| name == "Authorization"));
        let google = provider("google", "gemini_native", AuthMethod::ApiKey);
        let sent = headers(&google, Some("gem-key"), false).expect("headers");
        assert!(sent.contains(&("x-goog-api-key".to_string(), "gem-key".to_string())));
        let local = provider("ollama", "ollama_native", AuthMethod::None);
        assert!(headers(&local, None, false).expect("headers").is_empty());
    }

    #[test]
    fn organization_project_and_version_headers_are_validated() {
        let mut sensitivity = provider("openai", "openai_chat_completions", AuthMethod::ApiKey);
        sensitivity.organization = Some("org-123".to_string());
        sensitivity.project = Some("proj-456".to_string());
        let sent = headers(&sensitivity, None, false).expect("headers");
        assert!(sent.contains(&("OpenAI-Organization".to_string(), "org-123".to_string())));
        assert!(sent.contains(&("OpenAI-Project".to_string(), "proj-456".to_string())));
        assert!(validate_header_value("organization", "org\ninjected").is_err());
        assert!(validate_header_value("x", &"a".repeat(300)).is_err());
        sensitivity.headers = vec![("X-Tenant".to_string(), "team-1".to_string())];
        let sent = headers(&sensitivity, None, false).expect("headers");
        assert!(sent.contains(&("X-Tenant".to_string(), "team-1".to_string())));
        sensitivity.headers = vec![("Authorization".to_string(), "Bearer stolen".to_string())];
        assert!(headers(&sensitivity, None, false).is_err());
    }
}
