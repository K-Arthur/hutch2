//! Per-role model overrides from `router.json`: `default_agent`, `vision_qc`,
//! `voice_fast`, and `background_routine`. Roles only select declared models;
//! policy gates and spend caps still apply to every routed request.

use std::collections::BTreeMap;

use crate::json::Json;

use super::effort::CanonicalEffort;
use super::registry;
use super::types::ProviderRecord;

pub const ROLE_DEFAULT_AGENT: &str = "default_agent";
pub const ROLE_VISION_QC: &str = "vision_qc";
pub const ROLE_VOICE_FAST: &str = "voice_fast";
pub const ROLE_BACKGROUND_ROUTINE: &str = "background_routine";

const KNOWN_ROLES: &[&str] = &[
    ROLE_DEFAULT_AGENT,
    ROLE_VISION_QC,
    ROLE_VOICE_FAST,
    ROLE_BACKGROUND_ROUTINE,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleRoute {
    pub provider: String,
    pub model: String,
    pub reasoning_effort: Option<String>,
}

impl RoleRoute {
    pub fn to_json(&self) -> Json {
        let mut entries = vec![
            ("provider".to_string(), Json::string(&self.provider)),
            ("model".to_string(), Json::string(&self.model)),
        ];
        if let Some(effort) = &self.reasoning_effort {
            entries.push(("reasoning_effort".to_string(), Json::string(effort)));
        }
        Json::Object(entries)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleRouting {
    pub default_agent: Option<RoleRoute>,
    pub vision_qc: Option<RoleRoute>,
    pub voice_fast: Option<RoleRoute>,
    pub background_routine: Option<RoleRoute>,
}

impl RoleRouting {
    pub fn is_empty(&self) -> bool {
        self.default_agent.is_none()
            && self.vision_qc.is_none()
            && self.voice_fast.is_none()
            && self.background_routine.is_none()
    }

    pub fn get(&self, role: &str) -> Option<&RoleRoute> {
        match role {
            ROLE_DEFAULT_AGENT => self.default_agent.as_ref(),
            ROLE_VISION_QC => self.vision_qc.as_ref(),
            ROLE_VOICE_FAST => self.voice_fast.as_ref(),
            ROLE_BACKGROUND_ROUTINE => self.background_routine.as_ref(),
            _ => None,
        }
    }

    pub fn set(&mut self, role: &str, route: RoleRoute) -> Result<(), String> {
        match role {
            ROLE_DEFAULT_AGENT => self.default_agent = Some(route),
            ROLE_VISION_QC => self.vision_qc = Some(route),
            ROLE_VOICE_FAST => self.voice_fast = Some(route),
            ROLE_BACKGROUND_ROUTINE => self.background_routine = Some(route),
            other => return Err(format!("unknown role {other}")),
        }
        Ok(())
    }

    pub fn parse(value: Option<&Json>) -> Result<Self, String> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        if matches!(value, Json::Null) {
            return Ok(Self::default());
        }
        let entries = value
            .as_object()
            .ok_or_else(|| "router config: roles must be an object".to_string())?;
        let mut roles = Self::default();
        for (role, item) in entries {
            if !KNOWN_ROLES.contains(&role.as_str()) {
                return Err(format!("router config: roles has unknown role {role}"));
            }
            roles.set(role, parse_role_route(item, role)?)?;
        }
        Ok(roles)
    }

    pub fn to_json(&self) -> Json {
        let mut entries = Vec::new();
        for (name, route) in [
            (ROLE_DEFAULT_AGENT, &self.default_agent),
            (ROLE_VISION_QC, &self.vision_qc),
            (ROLE_VOICE_FAST, &self.voice_fast),
            (ROLE_BACKGROUND_ROUTINE, &self.background_routine),
        ] {
            if let Some(route) = route {
                entries.push((name.to_string(), route.to_json()));
            }
        }
        Json::Object(entries)
    }

    /// Select an explicit/auto role route for a request. Returns `None` when
    /// normal difficulty-rule selection should run.
    pub fn select(
        &self,
        request: &super::routing::RunRequest,
        needs: &super::routing::CapabilityNeeds,
    ) -> Result<Option<SelectedRole>, String> {
        if let Some(role) = request.role.as_deref() {
            if !KNOWN_ROLES.contains(&role) {
                return Err(format!(
                    "unknown_role: {role} is not a configured model role"
                ));
            }
            return Ok(self.get(role).map(|route| SelectedRole {
                role: role.to_string(),
                route: route.clone(),
            }));
        }
        let needs_vision = needs.modality.as_deref() == Some("image") || needs.tool_images;
        if needs_vision {
            return Ok(self.vision_qc.as_ref().map(|route| SelectedRole {
                role: ROLE_VISION_QC.to_string(),
                route: route.clone(),
            }));
        }
        if request.prefer_off_peak
            && let Some(route) = &self.background_routine
        {
            return Ok(Some(SelectedRole {
                role: ROLE_BACKGROUND_ROUTINE.to_string(),
                route: route.clone(),
            }));
        }
        Ok(self.default_agent.as_ref().map(|route| SelectedRole {
            role: ROLE_DEFAULT_AGENT.to_string(),
            route: route.clone(),
        }))
    }

    /// Validate role targets against declared providers/models and fail closed
    /// if `vision_qc` points at a model without declared vision.
    pub fn validate(&self, providers: &BTreeMap<String, ProviderRecord>) -> Result<(), String> {
        for role in KNOWN_ROLES {
            let Some(route) = self.get(role) else {
                continue;
            };
            let record = providers
                .get(&route.provider)
                .ok_or_else(|| format!("roles.{role} names unknown provider {}", route.provider))?;
            let model = registry::find_model(&record.models, &route.model).ok_or_else(|| {
                format!(
                    "roles.{role} names model {} not declared by {}",
                    route.model, route.provider
                )
            })?;
            if *role == ROLE_VISION_QC {
                let caps = registry::model_capabilities(&record.provider, model);
                if !caps.supports_vision {
                    return Err(format!(
                        "vision_not_supported: roles.vision_qc model {} on {} does not declare vision",
                        model.id, route.provider
                    ));
                }
            }
            if let Some(raw) = &route.reasoning_effort {
                CanonicalEffort::parse(raw)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedRole {
    pub role: String,
    pub route: RoleRoute,
}

fn parse_role_route(value: &Json, role: &str) -> Result<RoleRoute, String> {
    let entries = value
        .as_object()
        .ok_or_else(|| format!("roles.{role} must be an object"))?;
    for (key, _) in entries {
        if !matches!(key.as_str(), "provider" | "model" | "reasoning_effort") {
            return Err(format!("roles.{role} has unknown field {key}"));
        }
    }
    let provider = required_string(value, "provider", role)?;
    let model = required_string(value, "model", role)?;
    let reasoning_effort = match value.get("reasoning_effort") {
        None | Some(Json::Null) => None,
        Some(Json::String(text)) => {
            CanonicalEffort::parse(text)?;
            Some(text.clone())
        }
        Some(_) => {
            return Err(format!("roles.{role}.reasoning_effort must be a string"));
        }
    };
    Ok(RoleRoute {
        provider,
        model,
        reasoning_effort,
    })
}

fn required_string(value: &Json, key: &str, role: &str) -> Result<String, String> {
    let Some(text) = value.get(key).and_then(Json::as_str) else {
        return Err(format!("roles.{role}.{key} must be a string"));
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(format!("roles.{role}.{key} must not be empty"));
    }
    Ok(trimmed.to_string())
}
