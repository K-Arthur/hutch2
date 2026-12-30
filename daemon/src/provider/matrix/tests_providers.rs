use super::*;
use crate::provider::auth::AuthKind;
use crate::provider::types::ProviderKind;

const REQUIRED_PROVIDERS: &[&str] = &[
    "opencode",
    "opencode-go",
    "anthropic",
    "google",
    "minimax",
    "moonshot",
    "kimi",
    "openai",
    "qwen",
    "xai",
    "zai",
    "mistral",
    "deepseek",
    "github-copilot",
    "alibaba",
    "xiaomi",
    "stepfun",
    "volcengine",
    "tencent",
    "qianfan",
    "cohere",
    "synthetic",
    "venice",
    "arcee",
    "vydra",
    "gmi",
    "claude-max-proxy",
    "amazon-bedrock",
    "amazon-bedrock-mantle",
    "anthropic-vertex",
    "cloudflare-ai-gateway",
    "vercel",
    "openrouter",
    "clawrouter",
    "litellm",
    "microsoft-foundry",
    "groq",
    "cerebras",
    "together",
    "fireworks",
    "nvidia",
    "huggingface",
    "deepinfra",
    "chutes",
    "novita",
    "kilocode",
    "byteplus",
    "ollama-cloud",
    "ollama",
    "lmstudio",
    "vllm",
    "sglang",
    "ds4",
    "custom",
    "chatgpt",
    "claude",
    "claude-cli",
    "gemini-cli",
];

#[test]
fn discovery_matrix_providers_are_registered_without_ambiguous_entries() {
    for id in REQUIRED_PROVIDERS {
        assert!(find(id).is_some(), "missing provider integration {id}");
    }
    assert!(
        find("inferrs").is_none(),
        "ambiguous inferrs must stay research-only"
    );
    assert!(RESEARCH_ONLY.iter().any(|(id, _)| *id == "inferrs"));
}

#[test]
fn distinct_billing_and_account_routes_stay_separate() {
    let zen = find("opencode").expect("opencode");
    let go = find("opencode-go").expect("opencode-go");
    assert_ne!(zen.id, go.id);
    assert_eq!(zen.kind, ProviderKind::Other);
    assert!(go.plan);
    assert_ne!(zen.api_base, go.api_base);
    assert!(go.auth.iter().any(|route| route.kind == AuthKind::PlanKey));

    let moonshot = find("moonshot").expect("moonshot");
    let kimi = find("kimi").expect("kimi");
    assert_ne!(moonshot.api_base, kimi.api_base);
    assert!(!kimi.aliases.is_empty());

    let openai = find("openai").expect("openai");
    let chatgpt = find("chatgpt").expect("chatgpt");
    assert_ne!(openai.billing, chatgpt.billing);
    assert!(
        openai
            .auth
            .iter()
            .all(|route| route.kind != AuthKind::CliSession)
    );
    assert!(
        chatgpt
            .auth
            .iter()
            .any(|route| route.kind == AuthKind::OAuth)
    );

    let qwen = find("qwen").expect("qwen");
    for kind in [AuthKind::ApiKey, AuthKind::PlanKey, AuthKind::OAuth] {
        assert!(qwen.auth.iter().any(|route| route.kind == kind), "{kind:?}");
    }
    let zai = find("zai").expect("zai");
    assert!(zai.auth.iter().any(|route| route.kind == AuthKind::PlanKey));
}

#[test]
fn subscription_cli_and_proxy_restrictions_are_explicit() {
    let claude = find("claude").expect("claude");
    assert_eq!(claude.status, IntegrationStatus::Restricted);
    assert!(
        claude
            .auth
            .iter()
            .any(|route| route.status == AuthStatus::Prohibited)
    );
    assert!(claude.prohibition.is_some());

    let claude_cli = find("claude-cli").expect("claude-cli");
    assert_eq!(claude_cli.group, IntegrationGroup::CodingRuntime);
    assert!(
        claude_cli
            .auth
            .iter()
            .all(|route| route.kind == AuthKind::CliSession)
    );
    assert!(
        claude_cli
            .auth
            .iter()
            .any(|route| route.note.contains("owns"))
    );

    let google = find("google").expect("google");
    assert!(
        google
            .auth
            .iter()
            .all(|route| route.kind != AuthKind::OAuth || route.status != AuthStatus::Supported)
    );
    let xai = find("xai").expect("xai");
    assert!(
        xai.auth
            .iter()
            .all(|route| route.kind != AuthKind::OAuth || route.status != AuthStatus::Supported)
    );

    let proxy = find("claude-max-proxy").expect("claude-max-proxy");
    assert_eq!(proxy.group, IntegrationGroup::ThirdPartyProxy);
    assert_eq!(proxy.status, IntegrationStatus::Restricted);
    assert_ne!(proxy.compatible_of, Some("anthropic"));
    assert!(proxy.notes.contains("not an official Anthropic route"));

    let gemini_cli = find("gemini-cli").expect("gemini-cli");
    assert_eq!(gemini_cli.status, IntegrationStatus::Deprecated);
    assert!(
        gemini_cli
            .auth
            .iter()
            .all(|route| !route.status.is_connectable())
    );
}
