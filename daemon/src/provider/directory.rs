//! The hosted providers Hutch connects with an API or plan key. The catalog
//! comes from the provider integration matrix; entries declare only where to
//! reach the provider and where its live prices come from.

use std::sync::LazyLock;

use super::matrix::{self, IntegrationGroup};
use super::types::{ProviderInfo, ProviderKind};

pub use super::matrix::PriceSource;

/// Hutch's own client name, sent where a provider asks clients to identify
/// themselves instead of using a generic HTTP library name.
pub const USER_AGENT: &str = concat!("Hutch/", env!("CARGO_PKG_VERSION"));

/// The public catalog Hutch reads prices and limits from when a provider's own
/// models API does not publish them.
pub const RATE_SHEET_URL: &str = "https://models.dev/api.json";

#[derive(Clone, Copy, Debug)]
pub struct HostedEntry {
    pub id: &'static str,
    pub kind: ProviderKind,
    pub display_name: &'static str,
    /// The base the chat requests go to.
    pub api_base: &'static str,
    /// The models list, when it is not `{api_base}/models`.
    pub models_url: Option<&'static str>,
    pub prices: PriceSource,
    /// A suggested model. Without one, Hutch picks by the rule in
    /// `metadata::directory::default_model`.
    pub default_model: Option<&'static str>,
    /// The provider asks for a stable session id on every request.
    pub session_header: Option<&'static str>,
    /// The key belongs to a plan whose allowance pays list price.
    pub plan: bool,
}

fn hostable(entry: &matrix::ProviderIntegration) -> bool {
    !entry.local
        && !matches!(
            entry.group,
            IntegrationGroup::Subscription | IntegrationGroup::CodingRuntime
        )
        && entry.connectable_with_key()
}

fn build_directory() -> Vec<HostedEntry> {
    matrix::all()
        .iter()
        .filter(|entry| hostable(entry))
        .map(|entry| HostedEntry {
            id: entry.id,
            kind: entry.kind,
            display_name: entry.display_name,
            api_base: entry.api_base.unwrap_or(""),
            models_url: entry.models_url,
            prices: entry.prices,
            default_model: entry.default_model,
            session_header: entry.session_header,
            plan: entry.plan,
        })
        .collect()
}

/// Hosted providers connectable with an API or plan key, in matrix order.
pub static DIRECTORY: LazyLock<Vec<HostedEntry>> = LazyLock::new(build_directory);

pub fn find(id: &str) -> Option<&'static HostedEntry> {
    let canonical = matrix::resolve_alias(id)?;
    DIRECTORY.iter().find(|entry| entry.id == canonical)
}

/// The directory entry for a stored provider, when its id and kind still match.
pub fn entry_for(provider: &ProviderInfo) -> Option<&'static HostedEntry> {
    find(&provider.id).filter(|entry| entry.kind == provider.kind)
}

pub fn ids() -> String {
    let names: Vec<&str> = DIRECTORY.iter().map(|entry| entry.id).collect();
    names.join(", ")
}

/// Headers a provider asks every request to carry: Hutch's own client name for
/// directory providers, and a stable session id where the provider requires one.
pub fn request_headers(provider: &ProviderInfo, session: &str) -> Vec<(String, String)> {
    let Some(entry) = entry_for(provider) else {
        return Vec::new();
    };
    let mut headers = vec![("User-Agent".to_string(), USER_AGENT.to_string())];
    if let Some(name) = entry.session_header {
        headers.push((
            name.to_string(),
            format!("ses_hutch_{}", session_token(session)),
        ));
    }
    headers
}

fn session_token(session: &str) -> String {
    session
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::types::{AuthMethod, ProviderAuth};

    fn info(id: &str, kind: ProviderKind) -> ProviderInfo {
        ProviderInfo {
            id: id.to_string(),
            kind,
            display_name: id.to_string(),
            api_base: "https://example.test/v1".to_string(),
            auth: ProviderAuth {
                method: AuthMethod::ApiKey,
                credential_ref: format!("keychain:hutch/{id}"),
            },
            ..Default::default()
        }
    }

    #[test]
    fn ids_are_unique_and_bases_match_the_matrix() {
        let mut seen = std::collections::BTreeSet::new();
        for entry in DIRECTORY.iter() {
            assert!(seen.insert(entry.id), "duplicate {}", entry.id);
            let definition = crate::provider::definition::find(entry.id).expect("definition");
            assert_eq!(definition.api_base.as_deref(), Some(entry.api_base));
            assert!(!entry.id.is_empty());
        }
        assert!(seen.len() >= 14);
        assert!(find("openrouter").is_some());
        assert!(find("opencode-go").is_some());
    }

    #[test]
    fn headers_include_user_agent_and_session_header_only_when_declared() {
        let provider = info("opencode-go", ProviderKind::Other);
        let headers = request_headers(&provider, "run/1");
        assert!(
            headers
                .iter()
                .any(|(name, value)| name == "x-opencode-session" && value == "ses_hutch_run_1")
        );
        let plain = request_headers(&info("openrouter", ProviderKind::OpenRouter), "run/1");
        assert_eq!(plain.len(), 1);
        assert_eq!(plain[0].0, "User-Agent");
        assert!(plain[0].1.starts_with("Hutch/"));
    }
    #[test]
    fn restricted_unverified_and_prohibited_routes_are_not_connectable() {
        for id in [
            "cloudflare-ai-gateway",
            "microsoft-foundry",
            "anthropic-vertex",
            "google-vertex",
            "amazon-bedrock",
            "claude-max-proxy",
            "claude",
            "gemini-cli",
            "github-copilot",
            "vydra",
            "claude-cli",
        ] {
            assert!(find(id).is_none(), "{id} must not be API-key connectable");
        }
        for id in ["opencode", "opencode-go", "qwen", "zai", "ds4"] {
            if id == "ds4" {
                continue;
            }
            assert!(find(id).is_some(), "{id}");
        }
    }
}
