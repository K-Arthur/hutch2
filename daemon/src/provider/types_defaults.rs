use super::types::*;

pub fn default_zdr_note() -> String {
    "Zero Data Retention covers inference routing only; it never covers plugins or web search."
        .to_string()
}

pub fn default_variants(kind: ProviderKind) -> Variants {
    let enabled = kind == ProviderKind::OpenRouter;
    let variant = |shorthand: &str, use_for: &str, constraints: &[&str]| Variant {
        enabled,
        shorthand: shorthand.to_string(),
        use_for: use_for.to_string(),
        constraints: constraints.iter().map(|value| value.to_string()).collect(),
    };
    Variants {
        floor: variant(
            ":floor",
            "cheap watcher and checker work",
            &["cheapest viable endpoint"],
        ),
        nitro: variant(":nitro", "where speed matters", &["throughput first"]),
        exacto: variant(
            ":exacto",
            "tool-calling-heavy runs",
            &["endpoints with strong tool support"],
        ),
        free: variant(
            ":free",
            "only where its rate limits cannot stall a real task",
            &[
                "never the default for a user-visible run",
                "labelled as free",
            ],
        ),
    }
}

pub fn default_routing() -> RoutingConfig {
    RoutingConfig {
        order: Vec::new(),
        only: Vec::new(),
        ignore: Vec::new(),
        sort: "price".to_string(),
        max_price: MaxPrice {
            prompt: None,
            completion: None,
            request: None,
        },
        data_collection: "deny".to_string(),
        require_parameters: true,
        allow_fallbacks: false,
    }
}

pub fn default_zdr(kind: ProviderKind) -> Zdr {
    let openrouter = kind == ProviderKind::OpenRouter;
    Zdr {
        enabled: openrouter,
        scope: "inference_routing_only".to_string(),
        excludes: vec!["plugins".to_string(), "web_search".to_string()],
        enforcement: ZdrEnforcement::PerRequest,
        provider_flag: openrouter.then(|| "zdr".to_string()),
        note: default_zdr_note(),
    }
}

impl Default for ProviderInfo {
    fn default() -> Self {
        Self {
            id: String::new(),
            kind: ProviderKind::Other,
            display_name: String::new(),
            api_base: String::new(),
            auth: ProviderAuth {
                method: AuthMethod::None,
                credential_ref: String::new(),
            },
            protocol: None,
            region: None,
            runtimes: Vec::new(),
            organization: None,
            project: None,
            api_version: None,
            headers: Vec::new(),
        }
    }
}

impl Default for ModelMetadata {
    fn default() -> Self {
        Self {
            id: String::new(),
            display_name: String::new(),
            metadata_source: String::new(),
            fetched_at: None,
            context_length: 0,
            max_output_tokens: 0,
            hard_limit_tokens: None,
            compaction_trigger_tokens: None,
            output_cap_tokens: None,
            tier: Tier::Balanced,
            pricing: Pricing {
                currency: "USD".to_string(),
                source: String::new(),
                fetched_at: String::new(),
                prompt_per_token: 0.0,
                completion_per_token: 0.0,
                cache_read_per_token: None,
                cache_write_per_token: None,
                endpoint: None,
                model_level: true,
            },
            supported_parameters: Vec::new(),
            modalities: Vec::new(),
            caching: Caching {
                supported: false,
                modes: Vec::new(),
                min_tokens: None,
                cache_read_priced: false,
            },
            tool_formats: Vec::new(),
            execution_modes: Vec::new(),
            responses_api: None,
            canonical_id: None,
            aliases: Vec::new(),
            route_capabilities: Vec::new(),
        }
    }
}
