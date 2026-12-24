use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderKind {
    Anthropic,
    OpenAi,
    OpenRouter,
    Ollama,
    LmStudio,
    Local,
    Other,
}

impl ProviderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAi => "openai",
            Self::OpenRouter => "openrouter",
            Self::Ollama => "ollama",
            Self::LmStudio => "lmstudio",
            Self::Local => "local",
            Self::Other => "other",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "anthropic" => Ok(Self::Anthropic),
            "openai" => Ok(Self::OpenAi),
            "openrouter" => Ok(Self::OpenRouter),
            "ollama" => Ok(Self::Ollama),
            "lmstudio" => Ok(Self::LmStudio),
            "local" => Ok(Self::Local),
            "other" => Ok(Self::Other),
            other => Err(format!("unknown provider kind {other}")),
        }
    }

    pub fn is_local(self) -> bool {
        matches!(self, Self::Ollama | Self::LmStudio | Self::Local)
    }

    pub fn is_hosted(self) -> bool {
        !self.is_local()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Frontier,
    Balanced,
    Cheap,
    Local,
}

impl Tier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Frontier => "frontier",
            Self::Balanced => "balanced",
            Self::Cheap => "cheap",
            Self::Local => "local",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "frontier" => Ok(Self::Frontier),
            "balanced" => Ok(Self::Balanced),
            "cheap" => Ok(Self::Cheap),
            "local" => Ok(Self::Local),
            other => Err(format!("unknown tier {other}")),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    Trivial,
    Standard,
    Hard,
}

impl Difficulty {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Trivial => "trivial",
            Self::Standard => "standard",
            Self::Hard => "hard",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "trivial" => Ok(Self::Trivial),
            "standard" => Ok(Self::Standard),
            "hard" => Ok(Self::Hard),
            other => Err(format!("unknown difficulty {other}")),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthMethod {
    ApiKey,
    OAuth,
    None,
}

impl AuthMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ApiKey => "api_key",
            Self::OAuth => "oauth",
            Self::None => "none",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "api_key" => Ok(Self::ApiKey),
            "oauth" => Ok(Self::OAuth),
            "none" => Ok(Self::None),
            other => Err(format!("unknown auth method {other}")),
        }
    }
}
#[derive(Clone, Debug)]
pub struct ProviderAuth {
    pub method: AuthMethod,
    pub credential_ref: String,
}

#[derive(Clone, Debug)]
pub struct ProviderInfo {
    pub id: String,
    pub kind: ProviderKind,
    pub display_name: String,
    pub api_base: String,
    pub auth: ProviderAuth,
}

#[derive(Clone, Debug)]
pub struct Pricing {
    pub currency: String,
    pub source: String,
    pub fetched_at: String,
    pub prompt_per_token: f64,
    pub completion_per_token: f64,
    pub cache_read_per_token: Option<f64>,
    pub cache_write_per_token: Option<f64>,
    pub endpoint: Option<String>,
    pub model_level: bool,
}

#[derive(Clone, Debug)]
pub struct Caching {
    pub supported: bool,
    pub modes: Vec<String>,
    pub min_tokens: Option<u32>,
    pub cache_read_priced: bool,
}

#[derive(Clone, Debug)]
pub struct ModelMetadata {
    pub id: String,
    pub display_name: String,
    pub metadata_source: String,
    pub fetched_at: Option<String>,
    pub context_length: u32,
    pub max_output_tokens: u32,
    pub hard_limit_tokens: Option<u32>,
    pub compaction_trigger_tokens: Option<u32>,
    pub output_cap_tokens: Option<u32>,
    pub tier: Tier,
    pub pricing: Pricing,
    pub supported_parameters: Vec<String>,
    pub modalities: Vec<String>,
    pub caching: Caching,
    pub tool_formats: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct MaxPrice {
    pub prompt: Option<f64>,
    pub completion: Option<f64>,
    pub request: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct RoutingConfig {
    pub order: Vec<String>,
    pub only: Vec<String>,
    pub ignore: Vec<String>,
    pub sort: String,
    pub max_price: MaxPrice,
    pub data_collection: String,
    pub require_parameters: bool,
    pub allow_fallbacks: bool,
}

#[derive(Clone, Debug)]
pub struct Fallback {
    pub bot_id: String,
    pub models: Vec<String>,
    pub triggers: Vec<String>,
    pub visible_in_transcript: bool,
}

#[derive(Clone, Debug)]
pub struct Variant {
    pub enabled: bool,
    pub shorthand: String,
    pub use_for: String,
    pub constraints: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Variants {
    pub floor: Variant,
    pub nitro: Variant,
    pub exacto: Variant,
    pub free: Variant,
}

impl Variants {
    pub fn get(&self, shorthand: &str) -> Option<&Variant> {
        match shorthand {
            ":floor" => Some(&self.floor),
            ":nitro" => Some(&self.nitro),
            ":exacto" => Some(&self.exacto),
            ":free" => Some(&self.free),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZdrEnforcement {
    PerRequest,
    PerBot,
}

impl ZdrEnforcement {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PerRequest => "per_request",
            Self::PerBot => "per_bot",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "per_request" => Ok(Self::PerRequest),
            "per_bot" => Ok(Self::PerBot),
            other => Err(format!("unknown zdr enforcement {other}")),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Zdr {
    pub enabled: bool,
    pub scope: String,
    pub excludes: Vec<String>,
    pub enforcement: ZdrEnforcement,
    pub provider_flag: Option<String>,
    pub note: String,
}

#[derive(Clone, Debug)]
pub struct BotKey {
    pub bot_id: String,
    pub key_ref: String,
    pub provider_spend_limit_usd: f64,
    pub limit_enforced_by: String,
    pub hutch_cap_usd: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct ProviderRecord {
    pub contract_version: String,
    pub provider: ProviderInfo,
    pub fetched_at: String,
    pub models: Vec<ModelMetadata>,
    pub routing: RoutingConfig,
    pub fallbacks: Vec<Fallback>,
    pub variants: Variants,
    pub zdr: Zdr,
    pub bot_keys: Vec<BotKey>,
}

impl ProviderRecord {
    pub fn model(&self, id: &str) -> Option<&ModelMetadata> {
        self.models.iter().find(|model| model.id == id)
    }

    pub fn bot_key(&self, bot_id: &str) -> Option<&BotKey> {
        self.bot_keys.iter().find(|key| key.bot_id == bot_id)
    }
}

#[derive(Clone, Debug)]
pub struct DifficultyRule {
    pub id: String,
    pub difficulty: Difficulty,
    pub tier: Tier,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, Default)]
pub struct BotChoice {
    pub sticky: bool,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub variant: Option<String>,
    pub zdr: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntentCheckerChoice {
    pub provider: String,
    pub model: String,
}
#[derive(Clone, Debug)]
pub struct RouterConfig {
    pub contract_version: String,
    pub provider_order: Vec<String>,
    pub difficulty_rules: Vec<DifficultyRule>,
    pub bots: BTreeMap<String, BotChoice>,
    pub pinned_notes: BTreeMap<String, String>,
    pub intent_checker: Option<IntentCheckerChoice>,
}

pub const CONTRACT_VERSION: &str = crate::versions::C4_CONTRACT_VERSION;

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
