use std::collections::BTreeSet;

use super::*;
use crate::provider::auth::AuthKind;
use crate::provider::directory;
use crate::provider::runtime::RuntimeId;
use crate::provider::types::ProviderKind;

#[test]
fn provider_definitions_cover_directory_local_and_subscription_catalogs_once() {
    let definitions = definitions();
    let mut ids = BTreeSet::new();
    for definition in definitions {
        assert!(
            ids.insert(definition.id.as_str()),
            "duplicate definition {}",
            definition.id
        );
    }
    assert!(directory::DIRECTORY.len() > 14);
    for entry in directory::DIRECTORY.iter() {
        assert!(find(entry.id).is_some(), "missing hosted {}", entry.id);
    }
    assert!(find("ollama").is_some() && find("lmstudio").is_some());
    assert!(find("chatgpt").is_some() && find("claude").is_some());
    for id in ["google", "xai", "moonshot", "opencode-go", "commandcode"] {
        assert!(find(id).is_some(), "missing {id}");
    }
    for id in [
        "opencode",
        "opencode-go",
        "minimax",
        "kimi",
        "qwen",
        "zai",
        "xiaomi",
        "volcengine",
        "tencent",
        "amazon-bedrock-mantle",
        "vercel",
        "litellm",
        "vllm",
        "sglang",
        "ds4",
        "custom",
        "claude-cli",
        "claude-max-proxy",
    ] {
        assert!(find(id).is_some(), "missing {id}");
    }
    assert!(find("inferrs").is_none());
    assert!(find("SpaceXAI").is_none());
}

#[test]
fn canonical_definitions_declare_honest_protocol_auth_and_runtime_support() {
    let anthropic = find("anthropic").expect("anthropic");
    assert_eq!(anthropic.protocol, ProviderProtocol::AnthropicMessages);
    assert!(anthropic.accepts_auth(AuthKind::ApiKey));
    assert!(!anthropic.accepts_auth(AuthKind::OAuth));
    assert!(anthropic.supports_runtime(RuntimeId::DirectApi));
    assert!(!anthropic.supports_runtime(RuntimeId::NativeCli));
    let openai = find("openai").expect("openai");
    assert_eq!(openai.protocol, ProviderProtocol::OpenAiChatCompletions);
    assert!(openai.supports_responses_api);
    let google = find("google").expect("google");
    assert_eq!(google.protocol, ProviderProtocol::GeminiNative);
    let plan = find("opencode-go").expect("plan");
    assert!(plan.plan);
    assert_eq!(plan.auth_methods, vec![AuthKind::PlanKey]);
    let local = find("ollama").expect("ollama");
    assert!(local.local);
    assert_eq!(local.kind, ProviderKind::Ollama);
    assert_eq!(local.auth_methods, vec![AuthKind::None]);
    assert!(local.supports_runtime(RuntimeId::LocalOpenAiCompatible));
    let claude = find("claude").expect("claude");
    assert!(claude.auth_methods.is_empty());
    assert!(claude.runtimes.is_empty());
    assert!(claude.prohibited_reason.is_some());
    assert!(!protocol_support(ProviderProtocol::Acp).images);
    assert!(protocol_support(ProviderProtocol::OpenAiResponses).responses);
}

#[test]
fn custom_provider_records_get_a_conservative_definition() {
    let info = crate::provider::types::ProviderInfo {
        id: "custom-gateway".to_string(),
        kind: ProviderKind::Other,
        display_name: "Custom Gateway".to_string(),
        api_base: "https://gateway.example/v1".to_string(),
        auth: crate::provider::types::ProviderAuth {
            method: crate::provider::types::AuthMethod::ApiKey,
            credential_ref: "env:CUSTOM_KEY".to_string(),
        },
        ..Default::default()
    };
    let definition = for_provider(&info);
    assert_eq!(definition.id.as_str(), "custom-gateway");
    assert_eq!(definition.protocol, ProviderProtocol::OpenAiCompatible);
    assert_eq!(definition.runtimes, vec![RuntimeId::DirectApi]);
    assert_eq!(definition.auth_methods, vec![AuthKind::ApiKey]);
}
