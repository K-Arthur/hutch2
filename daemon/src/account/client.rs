//! Account service HTTP calls over the daemon's existing HTTP transport.

use crate::json::{self, Json};
use crate::provider::{HttpRequest, HttpTransport, SystemHttp};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientError {
    pub status: u16,
    pub code: String,
    pub message: String,
}

impl ClientError {
    pub fn unavailable(message: impl Into<String>) -> Self {
        Self {
            status: 503,
            code: "account_unavailable".to_string(),
            message: message.into(),
        }
    }
}

pub fn request(
    method: &str,
    url: &str,
    token: &str,
    body: Option<Json>,
) -> Result<Json, ClientError> {
    let headers = vec![
        ("Authorization".to_string(), format!("Bearer {token}")),
        ("Content-Type".to_string(), "application/json".to_string()),
    ];
    let request = HttpRequest {
        method: method.to_string(),
        url: url.to_string(),
        headers,
        body: body.map(|value| value.to_string()),
    };
    let transport = SystemHttp;
    let response = transport
        .send(&request)
        .map_err(|_| ClientError::unavailable("the accounts service could not be reached"))?;
    let value = json::parse(&response.body).unwrap_or(Json::Null);
    if (200..=299).contains(&response.status) {
        return Ok(value);
    }
    let error = value.get("error");
    let code = error
        .and_then(|entry| entry.get("code"))
        .and_then(Json::as_str)
        .unwrap_or("account_error")
        .to_string();
    let message = error
        .and_then(|entry| entry.get("message"))
        .and_then(Json::as_str)
        .unwrap_or("the accounts service refused the request")
        .to_string();
    Err(ClientError {
        status: response.status,
        code,
        message,
    })
}

pub fn fetch_entitlement(
    base_url: &str,
    account_id: &str,
    token: &str,
) -> Result<Json, ClientError> {
    request(
        "GET",
        &format!("{base_url}/v1/accounts/{account_id}/entitlement"),
        token,
        None,
    )
}

pub fn register_device(
    base_url: &str,
    account_id: &str,
    token: &str,
    kind: &str,
    device_id: &str,
    name: &str,
) -> Result<Json, ClientError> {
    request(
        "POST",
        &format!("{base_url}/v1/accounts/{account_id}/devices"),
        token,
        Some(Json::object(vec![
            ("kind", Json::string(kind)),
            ("device_id", Json::string(device_id)),
            ("name", Json::string(name)),
        ])),
    )
}

pub fn sync_put(
    base_url: &str,
    account_id: &str,
    token: &str,
    ciphertext: &str,
) -> Result<Json, ClientError> {
    request(
        "POST",
        &format!("{base_url}/v1/sync/{account_id}"),
        token,
        Some(Json::object(vec![("ciphertext", Json::string(ciphertext))])),
    )
}

pub fn sync_get(base_url: &str, account_id: &str, token: &str) -> Result<Json, ClientError> {
    request(
        "GET",
        &format!("{base_url}/v1/sync/{account_id}"),
        token,
        None,
    )
}
