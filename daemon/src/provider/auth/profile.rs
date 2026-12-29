//! Account-scoped credential profile metadata. Profiles store only references
//! and non-secret facts; credential values stay in the OS keychain or the
//! permissioned fallback file.

use crate::json::Json;

use super::super::types::AuthMethod;

/// Authentication concern, independent from model and execution runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthKind {
    ApiKey,
    PlanKey,
    OAuth,
    CliSession,
    CloudIdentity,
    Environment,
    None,
}

impl AuthKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ApiKey => "api_key",
            Self::PlanKey => "plan_key",
            Self::OAuth => "oauth",
            Self::CliSession => "cli_session",
            Self::CloudIdentity => "cloud_identity",
            Self::Environment => "environment",
            Self::None => "none",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "api_key" => Self::ApiKey,
            "plan_key" => Self::PlanKey,
            "oauth" => Self::OAuth,
            "cli_session" => Self::CliSession,
            "cloud_identity" => Self::CloudIdentity,
            "environment" => Self::Environment,
            "none" => Self::None,
            _ => return None,
        })
    }

    pub fn from_auth_method(method: AuthMethod) -> Self {
        match method {
            AuthMethod::ApiKey => Self::ApiKey,
            AuthMethod::OAuth => Self::OAuth,
            AuthMethod::None => Self::None,
        }
    }

    /// Whether this profile can resolve to the provider API secret the direct
    /// router needs. CLI, OAuth and cloud identity are distinct auth methods.
    pub fn resolves_api_secret(self) -> bool {
        matches!(self, Self::ApiKey | Self::PlanKey | Self::Environment)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountProfile {
    pub id: String,
    pub provider_id: String,
    pub label: String,
    pub auth_kind: AuthKind,
    pub credential_ref: String,
    /// Non-secret identity hint (email, subject, plan or organisation).
    pub account_identifier: Option<String>,
    pub scopes: Vec<String>,
    /// Unix seconds when the credential expires, when the provider publishes it.
    pub expires_at: Option<u64>,
    pub created_at: u64,
    pub updated_at: u64,
    pub selected: bool,
}

impl AccountProfile {
    pub fn validate(&self) -> Result<(), String> {
        validate_segment("account id", &self.id)?;
        validate_segment("provider id", &self.provider_id)?;
        validate_label(&self.label)?;
        validate_credential_ref(&self.credential_ref)?;
        if let Some(identifier) = &self.account_identifier {
            validate_identifier(identifier)?;
        }
        for scope in &self.scopes {
            validate_scope(scope)?;
        }
        Ok(())
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("id", Json::string(&self.id)),
            ("provider", Json::string(&self.provider_id)),
            ("label", Json::string(&self.label)),
            ("auth_kind", Json::string(self.auth_kind.as_str())),
            ("credential_ref", Json::string(&self.credential_ref)),
            (
                "account_identifier",
                Json::from(self.account_identifier.clone()),
            ),
            (
                "scopes",
                Json::Array(self.scopes.iter().map(Json::string).collect()),
            ),
            ("expires_at", Json::from(self.expires_at)),
            ("created_at", Json::from(self.created_at)),
            ("updated_at", Json::from(self.updated_at)),
            ("selected", Json::from(self.selected)),
        ])
    }

    pub fn from_json(value: &Json, context: &str) -> Result<Self, String> {
        validate_account_keys(value, context)?;
        let text = |key: &str| {
            value
                .get(key)
                .and_then(Json::as_str)
                .map(str::to_string)
                .ok_or_else(|| format!("{context}: account is missing {key}"))
        };
        let auth_text = text("auth_kind")?;
        let auth_kind = AuthKind::parse(&auth_text)
            .ok_or_else(|| format!("{context}: unknown auth_kind {auth_text}"))?;
        let profile = Self {
            id: text("id")?,
            provider_id: text("provider")?,
            label: text("label")?,
            auth_kind,
            credential_ref: text("credential_ref")?,
            account_identifier: optional_identifier(value, context)?,
            scopes: parse_scopes(value, context)?,
            expires_at: optional_number(value, "expires_at", context)?,
            created_at: optional_number(value, "created_at", context)?.unwrap_or(0),
            updated_at: optional_number(value, "updated_at", context)?.unwrap_or(0),
            selected: value
                .get("selected")
                .and_then(Json::as_bool)
                .unwrap_or(false),
        };
        profile
            .validate()
            .map_err(|error| format!("{context}: {error}"))?;
        Ok(profile)
    }
}

fn validate_account_keys(value: &Json, context: &str) -> Result<(), String> {
    let entries = value
        .as_object()
        .ok_or_else(|| format!("{context}: account must be an object"))?;
    for (key, _) in entries {
        if !matches!(
            key.as_str(),
            "id" | "provider"
                | "label"
                | "auth_kind"
                | "credential_ref"
                | "account_identifier"
                | "scopes"
                | "expires_at"
                | "created_at"
                | "updated_at"
                | "selected"
        ) {
            return Err(format!("{context}: account has unknown field {key}"));
        }
    }
    Ok(())
}

fn optional_identifier(value: &Json, context: &str) -> Result<Option<String>, String> {
    match value.get("account_identifier") {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!(
            "{context}: account_identifier must be a string or null"
        )),
    }
}

fn parse_scopes(value: &Json, context: &str) -> Result<Vec<String>, String> {
    let Some(items) = value.get("scopes") else {
        return Ok(Vec::new());
    };
    let items = items
        .as_array()
        .ok_or_else(|| format!("{context}: scopes must be an array"))?;
    items
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_string)
                .ok_or_else(|| format!("{context}: scopes must be strings"))
        })
        .collect()
}

fn optional_number(value: &Json, key: &str, context: &str) -> Result<Option<u64>, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(item) => item
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("{context}: {key} must be a non-negative integer")),
    }
}

pub fn validate_account_id(value: &str) -> Result<(), String> {
    validate_segment("account id", value)
}

fn validate_segment(kind: &str, value: &str) -> Result<(), String> {
    if value.is_empty()
        || value.len() > 128
        || !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(format!("{kind} is malformed"));
    }
    Ok(())
}

fn validate_label(label: &str) -> Result<(), String> {
    if label.is_empty() || label.len() > 128 {
        return Err("account label must be 1..=128 bytes".to_string());
    }
    if label.chars().any(|ch| ch.is_control()) {
        return Err("account label may not contain control characters".to_string());
    }
    Ok(())
}

fn validate_credential_ref(reference: &str) -> Result<(), String> {
    if reference.len() > 512
        || reference.trim() != reference
        || reference
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err("credential_ref is malformed".to_string());
    }
    if !(reference.starts_with("keychain:") || reference.starts_with("env:")) {
        return Err("credential_ref must be keychain:... or env:...".to_string());
    }
    Ok(())
}

fn validate_identifier(identifier: &str) -> Result<(), String> {
    if identifier.len() > 256 || identifier.chars().any(|ch| ch.is_control()) {
        return Err("account identifier is malformed".to_string());
    }
    Ok(())
}

fn validate_scope(scope: &str) -> Result<(), String> {
    if scope.is_empty()
        || scope.len() > 128
        || scope
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err("account scope is malformed".to_string());
    }
    Ok(())
}

/// Credential state surfaced without reading any secret value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CredentialState {
    Configured,
    Expired,
    Missing,
    Unknown,
}

impl CredentialState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Configured => "configured",
            Self::Expired => "expired",
            Self::Missing => "missing",
            Self::Unknown => "unknown",
        }
    }
}

pub fn profile_state(profile: &AccountProfile, now: u64) -> CredentialState {
    if profile.expires_at.is_some_and(|expires| expires <= now) {
        CredentialState::Expired
    } else if profile.auth_kind == AuthKind::None {
        CredentialState::Configured
    } else {
        CredentialState::Unknown
    }
}
