use crate::sha256::sha256_hex;

use super::routing::RunRequest;
use super::types::{ModelMetadata, ProviderKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheMechanism {
    Explicit,
    Implicit,
    PassThrough,
    None,
}

impl CacheMechanism {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Explicit => "explicit",
            Self::Implicit => "implicit",
            Self::PassThrough => "pass_through",
            Self::None => "none",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptAssembly {
    pub prefix: String,
    pub volatile: String,
    pub stable_layers: Vec<&'static str>,
}

impl PromptAssembly {
    pub fn prefix_sha256(&self) -> String {
        sha256_hex(self.prefix.as_bytes())
    }
}

pub fn assemble(request: &RunRequest) -> PromptAssembly {
    let mut sections = Vec::new();
    let mut stable_layers = Vec::new();
    for (name, content) in [
        ("system", request.system.as_str()),
        ("memory", request.memory.as_str()),
        ("skills", request.skills.as_str()),
    ] {
        if request.private && name == "memory" {
            continue;
        }
        if content.is_empty() {
            continue;
        }
        stable_layers.push(name);
        sections.push(format!("[{name}]\n{content}"));
    }
    let mut volatile_parts: Vec<&str> = request
        .volatile_context
        .iter()
        .map(String::as_str)
        .filter(|value| !value.is_empty())
        .collect();
    volatile_parts.push(request.prompt.as_str());
    PromptAssembly {
        prefix: sections.join("\n\n"),
        volatile: volatile_parts.join("\n\n"),
        stable_layers,
    }
}

pub fn cache_mechanism(provider: ProviderKind, model: &ModelMetadata) -> CacheMechanism {
    if !model.caching.supported {
        return CacheMechanism::None;
    }
    if provider == ProviderKind::OpenRouter {
        return CacheMechanism::PassThrough;
    }
    match provider {
        ProviderKind::Anthropic if has_mode(model, "explicit") => CacheMechanism::Explicit,
        _ if has_mode(model, "implicit") => CacheMechanism::Implicit,
        _ => CacheMechanism::None,
    }
}

fn has_mode(model: &ModelMetadata, mode: &str) -> bool {
    model.caching.modes.iter().any(|value| value == mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> RunRequest {
        let mut request = RunRequest::new("summarise the note");
        request.system = "You are Hutch.".to_string();
        request.skills = "Use plain language.".to_string();
        request.volatile_context = vec!["run_id=run-1".to_string()];
        request
    }

    fn model(supported: bool, modes: &[&str]) -> ModelMetadata {
        ModelMetadata {
            id: "model".to_string(),
            display_name: "Model".to_string(),
            metadata_source: "live".to_string(),
            fetched_at: Some("2026-12-15T00:00:00Z".to_string()),
            context_length: 1000,
            max_output_tokens: 100,
            hard_limit_tokens: None,
            compaction_trigger_tokens: None,
            output_cap_tokens: None,
            tier: crate::provider::types::Tier::Cheap,
            pricing: crate::provider::types::Pricing {
                currency: "USD".to_string(),
                source: "provider_models_api".to_string(),
                fetched_at: "2026-12-15T00:00:00Z".to_string(),
                prompt_per_token: 0.0,
                completion_per_token: 0.0,
                cache_read_per_token: None,
                cache_write_per_token: None,
                endpoint: None,
                model_level: true,
            },
            supported_parameters: Vec::new(),
            modalities: vec!["text".to_string()],
            caching: crate::provider::types::Caching {
                supported,
                modes: modes.iter().map(|value| value.to_string()).collect(),
                min_tokens: None,
                cache_read_priced: false,
            },
            tool_formats: vec!["none".to_string()],
            execution_modes: crate::provider::capability::default_execution_modes(),
            responses_api: None,
            ..Default::default()
        }
    }

    #[test]
    fn orders_stable_layers_and_keeps_volatile_last() {
        let assembly = assemble(&request());
        assert_eq!(assembly.stable_layers, vec!["system", "skills"]);
        assert_eq!(
            assembly.prefix,
            "[system]\nYou are Hutch.\n\n[skills]\nUse plain language."
        );
        assert_eq!(assembly.volatile, "run_id=run-1\n\nsummarise the note");
        assert!(!assembly.prefix.contains("run_id"));
    }

    #[test]
    fn a_private_request_never_carries_the_memory_layer() {
        let mut request = request();
        request.memory = "SECRET-MEMORY".to_string();
        request.private = true;
        let assembly = assemble(&request);
        assert_eq!(assembly.stable_layers, vec!["system", "skills"]);
        assert!(!assembly.prefix.contains("SECRET-MEMORY"));
    }

    #[test]
    fn empty_layers_contribute_nothing() {
        let mut request = request();
        request.system.clear();
        request.skills.clear();
        let assembly = assemble(&request);
        assert!(assembly.prefix.is_empty());
        assert!(assembly.stable_layers.is_empty());
        assert_eq!(assembly.prefix_sha256(), sha256_hex(b""));
    }

    #[test]
    fn mechanism_comes_from_capability_declaration() {
        let explicit = model(true, &["explicit"]);
        assert_eq!(
            cache_mechanism(ProviderKind::Anthropic, &explicit),
            CacheMechanism::Explicit
        );
        assert_eq!(
            cache_mechanism(ProviderKind::OpenAi, &explicit),
            CacheMechanism::None
        );
        let implicit = model(true, &["implicit"]);
        assert_eq!(
            cache_mechanism(ProviderKind::OpenAi, &implicit),
            CacheMechanism::Implicit
        );
        assert_eq!(
            cache_mechanism(ProviderKind::OpenRouter, &implicit),
            CacheMechanism::PassThrough
        );
        assert_eq!(
            cache_mechanism(ProviderKind::OpenAi, &model(false, &[])),
            CacheMechanism::None
        );
        assert_eq!(
            cache_mechanism(ProviderKind::OpenRouter, &model(false, &[])),
            CacheMechanism::None
        );
    }
}
