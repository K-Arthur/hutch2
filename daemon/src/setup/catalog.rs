//! The providers first-run setup can connect, with the same defaults the
//! desktop offers. Metadata and keys are still fetched live; only the address
//! and the suggested model are declared here.

use std::path::PathBuf;

use crate::provider::types::ProviderKind;

use super::SetupError;

#[derive(Clone, Copy, Debug)]
pub struct HostedProfile {
    pub id: &'static str,
    pub kind: ProviderKind,
    pub display_name: &'static str,
    pub api_base: &'static str,
    pub default_model: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct LocalProfile {
    pub id: &'static str,
    pub kind: ProviderKind,
    pub display_name: &'static str,
    pub api_base: &'static str,
}

pub const HOSTED: [HostedProfile; 3] = [
    HostedProfile {
        id: "openrouter",
        kind: ProviderKind::OpenRouter,
        display_name: "OpenRouter",
        api_base: "https://openrouter.ai/api/v1",
        default_model: "deepseek/deepseek-v4.1-flash-1017",
    },
    HostedProfile {
        id: "anthropic",
        kind: ProviderKind::Anthropic,
        display_name: "Anthropic",
        api_base: "https://api.anthropic.com/v1",
        default_model: "claude-sonnet-4-5-20250929",
    },
    HostedProfile {
        id: "openai",
        kind: ProviderKind::OpenAi,
        display_name: "OpenAI",
        api_base: "https://api.openai.com/v1",
        default_model: "gpt-5.1",
    },
];

pub const LOCAL: [LocalProfile; 2] = [
    LocalProfile {
        id: "ollama",
        kind: ProviderKind::Ollama,
        display_name: "Ollama",
        api_base: "http://127.0.0.1:11434/v1",
    },
    LocalProfile {
        id: "lmstudio",
        kind: ProviderKind::LmStudio,
        display_name: "LM Studio",
        api_base: "http://127.0.0.1:1234/v1",
    },
];

pub fn hosted(id: &str) -> Result<HostedProfile, SetupError> {
    HOSTED
        .iter()
        .copied()
        .find(|profile| profile.id == id)
        .ok_or_else(|| {
            SetupError::invalid(
                "unknown_provider",
                format!("unknown provider {id}; use openrouter, anthropic or openai"),
            )
        })
}

pub fn local(id: &str) -> Result<LocalProfile, SetupError> {
    LOCAL
        .iter()
        .copied()
        .find(|profile| profile.id == id)
        .ok_or_else(|| {
            SetupError::invalid(
                "unknown_provider",
                format!("unknown local provider {id}; use ollama or lmstudio"),
            )
        })
}

pub fn credential_ref(profile: &HostedProfile) -> String {
    format!("keychain:hutch/{}", profile.id)
}

pub fn local_credential_ref() -> String {
    "env:HUTCH_LOCAL_AUTH_NONE".to_string()
}

pub fn local_api_base(
    profile: &LocalProfile,
    requested: Option<&str>,
) -> Result<String, SetupError> {
    let Some(requested) = requested.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(profile.api_base.to_string());
    };
    if !is_loopback_http(requested) {
        return Err(SetupError::invalid(
            "invalid_api_base",
            "a local API base must be http:// on 127.0.0.1, localhost or ::1",
        ));
    }
    Ok(requested.trim_end_matches('/').to_string())
}

pub fn is_loopback_http(value: &str) -> bool {
    let Some(rest) = value.trim().strip_prefix("http://") else {
        return false;
    };
    if rest.is_empty() || rest.contains('@') {
        return false;
    }
    let authority = rest.split('/').next().unwrap_or("");
    let host = if let Some(after) = authority.strip_prefix('[') {
        after.split(']').next().unwrap_or("")
    } else {
        authority
            .rsplit_once(':')
            .map(|(host, _)| host)
            .unwrap_or(authority)
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

pub fn default_workspace() -> PathBuf {
    if let Some(path) = std::env::var_os("HUTCH_DEFAULT_WORKSPACE") {
        return PathBuf::from(path);
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("Hutch")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loopback_http_bases_are_accepted() {
        assert!(is_loopback_http("http://127.0.0.1:11434/v1"));
        assert!(is_loopback_http("http://localhost:1234"));
        assert!(is_loopback_http("http://[::1]:1234/v1"));
        assert!(!is_loopback_http("https://127.0.0.1:11434/v1"));
        assert!(!is_loopback_http("http://example.com/v1"));
        assert!(!is_loopback_http("http://127.0.0.1@example.com/v1"));
    }

    #[test]
    fn unknown_providers_are_named() {
        assert!(hosted("mystery").is_err());
        assert!(local("lmstudio").is_ok());
    }
}
