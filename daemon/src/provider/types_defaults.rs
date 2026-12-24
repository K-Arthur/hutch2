use super::types::{MaxPrice, ProviderKind, RoutingConfig, Variant, Variants, Zdr, ZdrEnforcement};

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
