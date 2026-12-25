use crate::json::Json;
use crate::policy::config::PolicyFiles;

use super::off_peak::OffPeakDecision;
use super::policy_caps::clamp_max_price;
use super::registry::ModelCapabilities;
use super::roles::SelectedRole;
use super::types::*;

pub use super::route_resolve::resolve_route;

#[derive(Clone, Debug, Default)]
pub struct CapabilityNeeds {
    pub tools: bool,
    pub structured_outputs: bool,
    pub min_context: Option<u32>,
    pub modality: Option<String>,
    pub tool_images: bool,
    pub streaming: bool,
    pub persistent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedRoute {
    pub provider_id: String,
    pub model_id: String,
}

pub const DEFAULT_MAX_OUTPUT_TOKENS: u32 = 256;

/// Explicit output ceiling for one outbound provider request. Zero means the
/// caller did not choose a ceiling and receives the router default; every
/// ceiling is then bounded by the selected model's declared output maximum.
pub fn output_ceiling(configured: u32, model_max: u32) -> u32 {
    let requested = if configured == 0 {
        DEFAULT_MAX_OUTPUT_TOKENS
    } else {
        configured
    };
    requested.min(model_max.max(1)).max(1)
}

#[derive(Clone, Debug)]
pub struct RunRequest {
    pub bot_id: String,
    pub prompt: String,
    pub system: String,
    pub memory: String,
    pub skills: String,
    pub private: bool,
    pub volatile_context: Vec<String>,
    pub attachments: Vec<super::multimodal::ContentBlock>,
    pub tool_results: Vec<super::multimodal::ToolResultMessage>,
    pub difficulty: Difficulty,
    pub needs: CapabilityNeeds,
    pub user_visible: bool,
    pub zdr: bool,
    pub variant: Option<String>,
    pub max_tokens: u32,
    pub reasoning_effort: Option<String>,
    pub role: Option<String>,
    pub task_class: Option<String>,
    pub prefer_off_peak: bool,
    pub handoff: Option<crate::bots::handoff::Handoff>,
}

impl RunRequest {
    pub fn new(prompt: impl Into<String>) -> Self {
        Self {
            bot_id: "default".to_string(),
            prompt: prompt.into(),
            system: String::new(),
            memory: String::new(),
            skills: String::new(),
            private: false,
            volatile_context: Vec::new(),
            attachments: Vec::new(),
            tool_results: Vec::new(),
            difficulty: Difficulty::Standard,
            needs: CapabilityNeeds::default(),
            user_visible: true,
            zdr: false,
            variant: None,
            max_tokens: DEFAULT_MAX_OUTPUT_TOKENS,
            reasoning_effort: None,
            role: None,
            task_class: None,
            prefer_off_peak: false,
            handoff: None,
        }
    }

    /// Effective capability needs including image attachments and image-bearing
    /// tool results, so routing rejects non-vision endpoints before spend.
    pub fn effective_needs(&self) -> CapabilityNeeds {
        let mut needs = self.needs.clone();
        let attachment_images = self
            .attachments
            .iter()
            .any(|block| matches!(block, super::multimodal::ContentBlock::Image(_)));
        let tool_images = self
            .tool_results
            .iter()
            .any(super::multimodal::ToolResultMessage::has_images);
        let vision_role = self.role.as_deref() == Some(super::roles::ROLE_VISION_QC);
        if attachment_images || tool_images || vision_role {
            if needs.modality.is_none() {
                needs.modality = Some("image".to_string());
            }
            needs.tool_images |= tool_images;
        }
        needs
    }
}

#[derive(Clone, Debug)]
pub struct EffectiveRouting {
    pub order: Vec<String>,
    pub only: Vec<String>,
    pub ignore: Vec<String>,
    pub sort: String,
    pub max_price: MaxPrice,
    pub allow_fallbacks: bool,
    pub zdr_flag: Option<String>,
    pub quantizations: Option<Vec<String>>,
}

impl EffectiveRouting {
    pub fn provider_object(&self) -> Json {
        let mut entries: Vec<(String, Json)> = Vec::new();
        for (name, values) in [
            ("order", &self.order),
            ("only", &self.only),
            ("ignore", &self.ignore),
        ] {
            if !values.is_empty() {
                entries.push((
                    name.to_string(),
                    Json::Array(values.iter().map(Json::string).collect()),
                ));
            }
        }
        entries.push(("sort".to_string(), Json::string(&self.sort)));
        if let Some(max_price) = max_price_json(&self.max_price) {
            entries.push(("max_price".to_string(), max_price));
        }
        entries.push(("data_collection".to_string(), Json::string("deny")));
        entries.push(("require_parameters".to_string(), Json::from(true)));
        entries.push((
            "allow_fallbacks".to_string(),
            Json::from(self.allow_fallbacks),
        ));
        if let Some(flag) = &self.zdr_flag {
            entries.push((flag.clone(), Json::from(true)));
        }
        if let Some(quantizations) = &self.quantizations {
            entries.push((
                "quantizations".to_string(),
                Json::Array(quantizations.iter().map(Json::string).collect()),
            ));
        }
        Json::Object(entries)
    }
}

fn max_price_json(max_price: &MaxPrice) -> Option<Json> {
    let mut entries = Vec::new();
    if let Some(value) = max_price.prompt {
        entries.push(("prompt".to_string(), Json::from(value)));
    }
    if let Some(value) = max_price.completion {
        entries.push(("completion".to_string(), Json::from(value)));
    }
    if let Some(value) = max_price.request {
        entries.push(("request".to_string(), Json::from(value)));
    }
    (!entries.is_empty()).then_some(Json::Object(entries))
}

#[derive(Clone, Debug)]
pub struct RouteDecision {
    pub provider: ProviderRecord,
    pub model: ModelMetadata,
    pub rule_id: String,
    pub reason: String,
    pub tier: Tier,
    pub sticky: bool,
    pub variant: Option<String>,
    pub zdr: bool,
    pub routing: EffectiveRouting,
    pub fallback_chain: Vec<String>,
    pub fallback_triggers: Vec<String>,
    pub skipped_fallbacks: Vec<String>,
    pub capability_note: String,
    pub price_source: String,
    pub pinned_note: Option<String>,
    pub capabilities: ModelCapabilities,
    pub off_peak: OffPeakDecision,
    pub selected_role: Option<SelectedRole>,
}

pub(super) fn require_policy(policy: &PolicyFiles) -> Result<(), String> {
    if policy.config.available {
        return Ok(());
    }
    Err(format!(
        "policy is unavailable; provider max_price cannot be bounded: {}",
        policy
            .config
            .unavailable_reason
            .as_deref()
            .unwrap_or("no reason recorded")
    ))
}

pub(super) fn effective_routing(
    provider: &ProviderRecord,
    variant: Option<&str>,
    zdr: bool,
    model: &ModelMetadata,
    remaining: Option<f64>,
) -> EffectiveRouting {
    let mut routing = provider.routing.clone();
    match variant {
        Some(":floor") => routing.sort = "price".to_string(),
        Some(":nitro") => routing.sort = "throughput".to_string(),
        _ => {}
    }
    EffectiveRouting {
        max_price: clamp_max_price(
            &routing.max_price,
            remaining,
            model.context_length,
            model.max_output_tokens,
        ),
        order: routing.order,
        only: routing.only,
        ignore: routing.ignore,
        sort: routing.sort,
        allow_fallbacks: routing.allow_fallbacks,
        zdr_flag: if zdr {
            provider.zdr.provider_flag.clone()
        } else {
            None
        },
        quantizations: (provider.provider.kind == ProviderKind::OpenRouter
            && super::deepseek::is_deepseek_route(&provider.provider.id, &model.id))
        .then(|| {
            super::deepseek::ALLOWED_QUANTIZATIONS
                .iter()
                .map(|value| (*value).to_string())
                .collect()
        }),
    }
}
