//! The hosted providers Hutch connects with an API key. Each entry declares only
//! where to reach the provider and where its live prices come from; model lists,
//! context sizes and prices are always fetched live, never written here.

use super::types::{ProviderInfo, ProviderKind};

/// Hutch's own client name, sent where a provider asks clients to identify
/// themselves instead of using a generic HTTP library name.
pub const USER_AGENT: &str = concat!("Hutch/", env!("CARGO_PKG_VERSION"));

/// The public catalog Hutch reads prices and limits from when a provider's own
/// models API does not publish them.
pub const RATE_SHEET_URL: &str = "https://models.dev/api.json";

/// Where a provider's live prices and limits come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriceSource {
    /// The provider's own models API, handled by the OpenRouter fetcher.
    OpenRouter,
    /// The provider's own models API carries price and limits per model.
    ModelsApi,
    /// The rate sheet, under the first listed catalog id that prices the model.
    RateSheet(&'static [&'static str]),
}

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

const fn entry(
    id: &'static str,
    kind: ProviderKind,
    display_name: &'static str,
    api_base: &'static str,
    prices: PriceSource,
) -> HostedEntry {
    HostedEntry {
        id,
        kind,
        display_name,
        api_base,
        models_url: None,
        prices,
        default_model: None,
        session_header: None,
        plan: false,
    }
}

/// Vendors whose list price a no-markup reseller passes through, in lookup order.
const VENDORS: &[&str] = &[
    "commandcode",
    "anthropic",
    "openai",
    "google",
    "xai",
    "deepseek",
    "moonshotai",
    "zai",
    "minimax",
    "alibaba",
    "mistral",
];

pub const DIRECTORY: [HostedEntry; 14] = [
    HostedEntry {
        default_model: Some("deepseek/deepseek-v4.1-flash-1017"),
        ..entry(
            "openrouter",
            ProviderKind::OpenRouter,
            "OpenRouter",
            "https://openrouter.ai/api/v1",
            PriceSource::OpenRouter,
        )
    },
    HostedEntry {
        default_model: Some("claude-sonnet-4-5-20250929"),
        ..entry(
            "anthropic",
            ProviderKind::Anthropic,
            "Anthropic",
            "https://api.anthropic.com/v1",
            PriceSource::RateSheet(&["anthropic"]),
        )
    },
    HostedEntry {
        default_model: Some("gpt-5.1"),
        ..entry(
            "openai",
            ProviderKind::OpenAi,
            "OpenAI",
            "https://api.openai.com/v1",
            PriceSource::RateSheet(&["openai"]),
        )
    },
    entry(
        "google",
        ProviderKind::Other,
        "Google Gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai",
        PriceSource::RateSheet(&["google"]),
    ),
    entry(
        "xai",
        ProviderKind::Other,
        "xAI",
        "https://api.x.ai/v1",
        PriceSource::RateSheet(&["xai"]),
    ),
    entry(
        "mistral",
        ProviderKind::Other,
        "Mistral",
        "https://api.mistral.ai/v1",
        PriceSource::RateSheet(&["mistral"]),
    ),
    entry(
        "deepseek",
        ProviderKind::Other,
        "DeepSeek",
        "https://api.deepseek.com/v1",
        PriceSource::RateSheet(&["deepseek"]),
    ),
    entry(
        "groq",
        ProviderKind::Other,
        "Groq",
        "https://api.groq.com/openai/v1",
        PriceSource::RateSheet(&["groq"]),
    ),
    entry(
        "together",
        ProviderKind::Other,
        "Together AI",
        "https://api.together.xyz/v1",
        PriceSource::RateSheet(&["togetherai"]),
    ),
    entry(
        "fireworks",
        ProviderKind::Other,
        "Fireworks AI",
        "https://api.fireworks.ai/inference/v1",
        PriceSource::RateSheet(&["fireworks-ai"]),
    ),
    entry(
        "cerebras",
        ProviderKind::Other,
        "Cerebras",
        "https://api.cerebras.ai/v1",
        PriceSource::RateSheet(&["cerebras"]),
    ),
    entry(
        "moonshot",
        ProviderKind::Other,
        "Moonshot AI (Kimi)",
        "https://api.moonshot.ai/v1",
        PriceSource::RateSheet(&["moonshotai"]),
    ),
    HostedEntry {
        models_url: Some("https://opencode.ai/inference/go/v1/models"),
        session_header: Some("x-opencode-session"),
        plan: true,
        ..entry(
            "opencode-go",
            ProviderKind::Other,
            "OpenCode Go",
            "https://opencode.ai/inference/go/openai/v1",
            PriceSource::ModelsApi,
        )
    },
    HostedEntry {
        plan: true,
        session_header: Some("CommandCode-Session-Id"),
        ..entry(
            "commandcode",
            ProviderKind::Other,
            "Command Code",
            "https://api.commandcode.ai/provider/v1",
            PriceSource::RateSheet(VENDORS),
        )
    },
];

pub fn find(id: &str) -> Option<&'static HostedEntry> {
    DIRECTORY.iter().find(|entry| entry.id == id)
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
        }
    }

    #[test]
    fn ids_are_unique_and_bases_are_https() {
        let mut seen = std::collections::BTreeSet::new();
        for entry in DIRECTORY {
            assert!(seen.insert(entry.id), "duplicate {}", entry.id);
            assert!(entry.api_base.starts_with("https://"), "{}", entry.id);
            assert!(entry.kind.is_hosted(), "{}", entry.id);
        }
        assert_eq!(DIRECTORY.len() - 2, 12, "twelve providers plus two plans");
    }

    #[test]
    fn opencode_requests_carry_client_name_and_session() {
        let headers = request_headers(&info("opencode-go", ProviderKind::Other), "run-1");
        assert!(headers.contains(&("User-Agent".to_string(), USER_AGENT.to_string())));
        assert!(headers.contains(&(
            "x-opencode-session".to_string(),
            "ses_hutch_run_1".to_string()
        )));
    }

    #[test]
    fn unknown_or_retyped_providers_get_no_extra_headers() {
        assert!(request_headers(&info("custom", ProviderKind::Other), "r").is_empty());
        assert!(request_headers(&info("xai", ProviderKind::OpenAi), "r").is_empty());
        assert_eq!(
            request_headers(&info("xai", ProviderKind::Other), "r").len(),
            1
        );
    }
}
