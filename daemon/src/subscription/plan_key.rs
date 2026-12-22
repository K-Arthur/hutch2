//! Plan subscriptions that other apps reach with a key rather than a sign-in.
//! OpenCode Go and Command Code publish no OAuth flow for third-party apps;
//! both document the plan's own API key as the way other clients use the
//! plan. The key lives in the OS keychain. Hutch cannot revoke these keys,
//! so disconnecting forgets the key here and says where to delete it.

use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::provider::http::{HttpRequest, HttpResponse};
use crate::setup::SetupError;
use crate::supervisor::paths;

use super::config::Deps;
use super::store;

pub const USER_AGENT: &str = concat!("Hutch/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Copy, Debug)]
pub struct PlanProvider {
    pub id: &'static str,
    pub display_name: &'static str,
    pub api_base: &'static str,
    pub models_path: &'static str,
    pub chat_path: &'static str,
    pub usage_path: Option<&'static str>,
    /// Header the plan asks clients to send with a stable session id.
    pub session_header: Option<&'static str>,
    pub plans: &'static str,
    pub key_page: &'static str,
}

pub const PROVIDERS: [PlanProvider; 2] = [
    PlanProvider {
        id: "opencode-go",
        display_name: "OpenCode Go",
        api_base: "https://opencode.ai/inference/go",
        models_path: "/v1/models",
        chat_path: "/openai/v1/chat/completions",
        usage_path: Some("/v1/usage"),
        session_header: Some("x-opencode-session"),
        plans: "OpenCode Go, Go Plus and Go Teams",
        key_page: "https://opencode.ai/console",
    },
    PlanProvider {
        id: "commandcode",
        display_name: "Command Code",
        api_base: "https://api.commandcode.ai/provider/v1",
        models_path: "/models",
        chat_path: "/chat/completions",
        usage_path: None,
        session_header: Some("CommandCode-Session-Id"),
        plans: "Command Code GOAT, Pro, Max and Team (the Go plan has no API access)",
        key_page: "https://commandcode.ai/studio",
    },
];

pub fn provider(id: &str) -> Option<PlanProvider> {
    PROVIDERS.iter().copied().find(|provider| provider.id == id)
}

pub fn credential_ref(provider: &PlanProvider) -> String {
    crate::setup::catalog::key_ref_for(provider.id)
}

fn record_path(app_data: &Path, provider: &PlanProvider) -> PathBuf {
    app_data
        .join("subscriptions")
        .join(format!("{}.json", provider.id))
}

pub struct Connection {
    pub connected: bool,
    pub connected_at: Option<u64>,
    pub disconnected_at: Option<u64>,
}

impl Connection {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("signed_in", Json::Bool(self.connected)),
            ("plan_usage", Json::Bool(self.connected)),
            ("connected_at", Json::from(self.connected_at)),
            ("signed_out_at", Json::from(self.disconnected_at)),
        ])
    }
}

pub fn status(
    app_data: &Path,
    deps: &Deps,
    provider: &PlanProvider,
) -> Result<Connection, SetupError> {
    let record = load_record(app_data, provider)?;
    let key = deps
        .credentials
        .plan_key_resolve(&credential_ref(provider))
        .ok();
    Ok(Connection {
        connected: key.is_some(),
        connected_at: number(&record, "connected_at"),
        disconnected_at: number(&record, "disconnected_at"),
    })
}

/// Validates a key against the plan without storing it. A key that fails is
/// never kept, and an earlier working key stays in place.
pub fn verify(
    deps: &Deps,
    provider: &PlanProvider,
    raw_key: &str,
) -> Result<(String, Vec<String>), SetupError> {
    let key = validate_key(raw_key)?;
    if let Some(path) = provider.usage_path {
        let response = send(deps, provider, "GET", path, &key, None)?;
        if !(200..300).contains(&response.status) {
            return Err(plan_error(provider, &response));
        }
    }
    let models = models(deps, provider, &key)?;
    Ok((key, models))
}

/// Stores a validated plan key and records the connection.
pub fn keep(
    app_data: &Path,
    deps: &Deps,
    provider: &PlanProvider,
    key: &str,
) -> Result<(), SetupError> {
    deps.credentials
        .plan_key_store(&credential_ref(provider), key)
        .map_err(|error| SetupError::unavailable("keychain_unavailable", error))?;
    let record = Json::object(vec![
        ("provider", Json::string(provider.id)),
        ("method", Json::string("plan_key")),
        ("key_ref", Json::string(credential_ref(provider))),
        ("connected_at", Json::from(store::now())),
    ]);
    save_record(app_data, provider, &record)
}

/// Checks the key against the plan, then keeps it. A key that fails is
/// never stored, and an earlier working key stays in place.
pub fn connect(
    app_data: &Path,
    deps: &Deps,
    provider: &PlanProvider,
    raw_key: &str,
) -> Result<Vec<String>, SetupError> {
    let (key, models) = verify(deps, provider, raw_key)?;
    keep(app_data, deps, provider, &key)?;
    Ok(models)
}

pub fn disconnect(
    app_data: &Path,
    deps: &Deps,
    provider: &PlanProvider,
) -> Result<bool, SetupError> {
    let removed = deps
        .credentials
        .plan_key_remove(&credential_ref(provider))
        .map_err(|error| SetupError::unavailable("keychain_unavailable", error))?;
    let record = Json::object(vec![
        ("provider", Json::string(provider.id)),
        ("method", Json::string("plan_key")),
        ("disconnected_at", Json::from(store::now())),
    ]);
    save_record(app_data, provider, &record)?;
    Ok(removed)
}

pub fn stored_key(deps: &Deps, provider: &PlanProvider) -> Result<String, SetupError> {
    deps.credentials
        .plan_key_resolve(&credential_ref(provider))
        .map_err(|_| {
            SetupError::new(
                "sign_in_required",
                401,
                format!("Hutch has no {} key", provider.display_name),
            )
        })
}

pub fn models(deps: &Deps, provider: &PlanProvider, key: &str) -> Result<Vec<String>, SetupError> {
    let response = send(deps, provider, "GET", provider.models_path, key, None)?;
    if !(200..300).contains(&response.status) {
        return Err(plan_error(provider, &response));
    }
    let value = json::parse(&response.body)
        .map_err(|_| SetupError::unavailable("provider_rejected", "the model list is not JSON"))?;
    let entries = value
        .get("data")
        .or_else(|| value.get("models"))
        .and_then(Json::as_array)
        .ok_or_else(|| SetupError::unavailable("provider_rejected", "the model list is empty"))?;
    Ok(entries
        .iter()
        .filter_map(|entry| {
            entry
                .get("id")
                .or_else(|| entry.get("slug"))
                .and_then(Json::as_str)
                .map(str::to_string)
        })
        .collect())
}

/// The plan's usage windows, where the provider publishes them.
pub fn usage(deps: &Deps, provider: &PlanProvider, key: &str) -> Result<Option<Json>, SetupError> {
    let Some(path) = provider.usage_path else {
        return Ok(None);
    };
    let response = send(deps, provider, "GET", path, key, None)?;
    if !(200..300).contains(&response.status) {
        return Err(plan_error(provider, &response));
    }
    json::parse(&response.body)
        .map(|value| value.get("usage").cloned())
        .map_err(|_| SetupError::unavailable("provider_rejected", "the usage report is not JSON"))
}

/// A one-line chat completion on the plan. Returns the reply text.
pub fn test(
    deps: &Deps,
    provider: &PlanProvider,
    key: &str,
    model: &str,
) -> Result<String, SetupError> {
    let body = Json::object(vec![
        ("model", Json::string(model)),
        (
            "messages",
            Json::array(vec![Json::object(vec![
                ("role", Json::string("user")),
                ("content", Json::string("Reply with the single word: ready")),
            ])]),
        ),
        ("max_tokens", Json::from(16u64)),
    ]);
    let response = send(
        deps,
        provider,
        "POST",
        provider.chat_path,
        key,
        Some(body.to_string()),
    )?;
    if !(200..300).contains(&response.status) {
        return Err(plan_error(provider, &response));
    }
    let value = json::parse(&response.body)
        .map_err(|_| SetupError::unavailable("test_failed", "the test reply is not JSON"))?;
    value
        .get("choices")
        .and_then(Json::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("message"))
        .and_then(|message| message.get("content"))
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| SetupError::unavailable("test_failed", "the test reply has no text"))
}

fn send(
    deps: &Deps,
    provider: &PlanProvider,
    method: &str,
    path: &str,
    key: &str,
    body: Option<String>,
) -> Result<HttpResponse, SetupError> {
    let mut headers = vec![
        ("Authorization".to_string(), format!("Bearer {key}")),
        ("Accept".to_string(), "application/json".to_string()),
        ("User-Agent".to_string(), USER_AGENT.to_string()),
    ];
    if body.is_some() {
        headers.push(("Content-Type".to_string(), "application/json".to_string()));
        if let Some(header) = provider.session_header {
            let session = deps
                .entropy
                .value("session")
                .map_err(|error| SetupError::unavailable("entropy_unavailable", error))?;
            headers.push((header.to_string(), session));
        }
    }
    let base = deps.plan_base(provider.id, provider.api_base);
    deps.transport
        .send(&HttpRequest {
            method: method.to_string(),
            url: format!("{base}{path}"),
            headers,
            body,
        })
        .map_err(|error| {
            SetupError::unavailable(
                "provider_unavailable",
                format!("cannot reach {}: {error}", provider.display_name),
            )
        })
}

pub fn plan_error(provider: &PlanProvider, response: &HttpResponse) -> SetupError {
    let code = error_code(&response.body).unwrap_or_else(|| "no error code".to_string());
    let name = provider.display_name;
    let (ours, status, message): (&'static str, u16, String) = match response.status {
        401 => (
            "invalid_key",
            401,
            format!("{name} did not accept this key"),
        ),
        403 => (
            "plan_not_eligible",
            403,
            format!(
                "this {name} key has no plan with API access; plans that work: {}",
                provider.plans
            ),
        ),
        429 => (
            "plan_usage_limit",
            429,
            format!("the {name} plan's usage limit is reached for now"),
        ),
        500.. => (
            "provider_unavailable",
            502,
            format!("{name} is unavailable right now"),
        ),
        _ => (
            "provider_rejected",
            502,
            format!("{name} refused the request"),
        ),
    };
    SetupError::new(
        ours,
        status,
        format!("{message} (HTTP {}, {code})", response.status),
    )
}

fn error_code(body: &str) -> Option<String> {
    let value = json::parse(body).ok()?;
    let error = value.get("error")?;
    error
        .as_str()
        .or_else(|| error.get("code").and_then(Json::as_str))
        .or_else(|| error.get("type").and_then(Json::as_str))
        .map(str::to_string)
}

fn validate_key(raw: &str) -> Result<String, SetupError> {
    let key = raw.trim();
    if key.is_empty()
        || key.len() > 4096
        || key.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(SetupError::invalid(
            "invalid_key",
            "the key must be one line of up to 4096 characters with no spaces",
        ));
    }
    Ok(key.to_string())
}

fn load_record(app_data: &Path, provider: &PlanProvider) -> Result<Json, SetupError> {
    let path = record_path(app_data, provider);
    match std::fs::read_to_string(&path) {
        Ok(text) => json::parse(&text).map_err(|error| {
            SetupError::unavailable(
                "record_unavailable",
                format!("cannot read {}: {error}", path.display()),
            )
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Json::object(Vec::new())),
        Err(error) => Err(SetupError::unavailable(
            "record_unavailable",
            format!("cannot read {}: {error}", path.display()),
        )),
    }
}

fn save_record(app_data: &Path, provider: &PlanProvider, record: &Json) -> Result<(), SetupError> {
    let path = record_path(app_data, provider);
    paths::write_atomic(&path, &format!("{record}\n")).map_err(|error| {
        SetupError::unavailable(
            "record_unavailable",
            format!("cannot write {}: {error}", path.display()),
        )
    })
}

fn number(record: &Json, name: &str) -> Option<u64> {
    record.get(name).and_then(Json::as_u64)
}
