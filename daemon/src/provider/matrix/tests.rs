use std::collections::BTreeSet;

use super::*;
use crate::provider::capability_matrix::CapabilityName;
use crate::provider::protocol::ProviderProtocol;
use crate::provider::runtime::RuntimeId;

#[test]
fn ids_and_aliases_are_unique_and_resolve_once() {
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    for entry in all() {
        assert!(ids.insert(entry.id), "duplicate id {}", entry.id);
        assert!(
            names.insert(entry.id.to_ascii_lowercase()),
            "dup {}",
            entry.id
        );
        for alias in entry.aliases {
            assert!(
                names.insert(alias.to_ascii_lowercase()),
                "alias {alias} collides for {}",
                entry.id
            );
            assert_eq!(resolve_alias(alias), Some(entry.id));
        }
        assert_eq!(resolve_alias(entry.id), Some(entry.id));
    }
}

#[test]
fn protocol_and_compatibility_classification_is_truthful() {
    assert_eq!(
        find("openai").expect("openai").protocol,
        ProviderProtocol::OpenAiChatCompletions
    );
    assert_eq!(
        find("anthropic").expect("anthropic").protocol,
        ProviderProtocol::AnthropicMessages
    );
    assert_eq!(
        find("google").expect("google").protocol,
        ProviderProtocol::GeminiNative
    );
    let synthetic = find("synthetic").expect("synthetic");
    assert_eq!(synthetic.protocol, ProviderProtocol::AnthropicCompatible);
    assert_eq!(synthetic.compatible_of, Some("anthropic"));
    let vercel = find("vercel").expect("vercel");
    assert_eq!(vercel.protocol, ProviderProtocol::AnthropicCompatible);
    assert_eq!(vercel.compatible_of, Some("anthropic"));
    let mantle = find("amazon-bedrock-mantle").expect("mantle");
    assert_eq!(mantle.protocol, ProviderProtocol::OpenAiCompatible);
    let bedrock = find("amazon-bedrock").expect("bedrock");
    assert_eq!(bedrock.protocol, ProviderProtocol::BedrockConverse);
    assert_eq!(bedrock.status, IntegrationStatus::Unsupported);
    assert!(
        bedrock
            .auth
            .iter()
            .all(|route| !route.status.is_connectable())
    );
    assert_eq!(
        find("cloudflare-ai-gateway").expect("cf").status,
        IntegrationStatus::Unverified
    );
    assert!(
        find("microsoft-foundry")
            .expect("foundry")
            .api_base
            .is_none()
    );
    assert!(find("anthropic-vertex").expect("vertex").api_base.is_none());
}

#[test]
fn capabilities_never_advertise_unwired_media_or_search() {
    let vydra = find("vydra").expect("vydra");
    assert!(vydra.capabilities.is_empty());
    assert!(vydra.not_wired.contains(&CapabilityName::ImageGeneration));
    let xai = find("xai").expect("xai");
    assert!(xai.not_wired.contains(&CapabilityName::VideoGeneration));
    assert!(xai.not_wired.contains(&CapabilityName::WebSearch));
    assert!(!xai.capabilities.contains(&CapabilityName::WebSearch));
    let openrouter = find("openrouter").expect("openrouter");
    assert!(openrouter.capabilities.contains(&CapabilityName::WebSearch));
    for entry in all() {
        for name in entry.capabilities {
            assert!(
                !entry.not_wired.contains(name),
                "{} lists {name:?} both ways",
                entry.id
            );
        }
    }
}

#[test]
fn endpoints_follow_transport_policy_and_local_profiles_are_loopback() {
    for entry in all() {
        if let Some(base) = entry.api_base {
            if entry.local {
                assert!(base.starts_with("http://127.0.0.1:"), "{}={base}", entry.id);
            } else if entry.id == "litellm" || entry.id == "claude-max-proxy" {
                assert!(
                    base.starts_with("http://localhost") || base.starts_with("http://127.0.0.1")
                );
            } else {
                assert!(base.starts_with("https://"), "{}={base}", entry.id);
            }
        }
        for endpoint in entry.endpoints {
            assert!(endpoint.api_base.starts_with("https://"), "{}", entry.id);
        }
    }
    for entry in all() {
        if entry.local {
            assert!(entry.runtimes.contains(&RuntimeId::DirectApi));
        }
        if entry.group == IntegrationGroup::Subscription {
            assert!(!entry.connectable_with_key());
        }
    }
}
