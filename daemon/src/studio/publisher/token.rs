//! Platform OAuth token bundle. It lives only inside the credential store and
//! in memory during one adapter call; Debug output is redacted and it is never
//! written to plans, transcripts, logs or HTTP responses.

use crate::json::Json;
use crate::studio::util::RouteError;

#[derive(Clone)]
pub struct TokenBundle {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub token_type: Option<String>,
    pub expires_at: Option<String>,
    pub refresh_expires_at: Option<String>,
    pub expires_in: Option<u64>,
    pub refresh_expires_in: Option<u64>,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub external_account_id: Option<String>,
    pub scopes: Vec<String>,
}

impl std::fmt::Debug for TokenBundle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TokenBundle")
            .field("access_token", &"<redacted>")
            .field(
                "refresh_token",
                &self.refresh_token.as_ref().map(|_| "<redacted>"),
            )
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

impl TokenBundle {
    pub fn parse_secret(raw: &str) -> Result<Self, RouteError> {
        let value = crate::json::parse(raw).map_err(|_| {
            (
                502,
                "invalid_token_bundle".to_string(),
                "stored platform token is not valid JSON".to_string(),
            )
        })?;
        let obj = value.as_object().ok_or_else(|| {
            (
                502,
                "invalid_token_bundle".to_string(),
                "stored platform token must be an object".to_string(),
            )
        })?;
        let get_str = |key: &str| {
            obj.iter()
                .find(|(name, _)| name == key)
                .and_then(|(_, item)| item.as_str())
                .map(str::to_string)
        };
        let get_u64 = |key: &str| {
            obj.iter()
                .find(|(name, _)| name == key)
                .and_then(|(_, item)| item.as_u64())
        };
        let access_token = get_str("access_token").unwrap_or_default();
        let refresh_token = get_str("refresh_token").filter(|v| !v.is_empty());
        if access_token.is_empty() && refresh_token.is_none() {
            return Err((
                400,
                "token_missing".to_string(),
                "a platform token bundle needs an access_token or refresh_token".to_string(),
            ));
        }
        let scopes = value
            .get("scopes")
            .and_then(Json::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Json::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        Ok(Self {
            access_token,
            refresh_token,
            token_type: get_str("token_type"),
            expires_at: get_str("expires_at"),
            refresh_expires_at: get_str("refresh_expires_at"),
            expires_in: get_u64("expires_in"),
            refresh_expires_in: get_u64("refresh_expires_in"),
            client_id: get_str("client_id"),
            client_secret: get_str("client_secret"),
            external_account_id: get_str("external_account_id"),
            scopes,
        })
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("access_token", Json::string(&self.access_token)),
            ("refresh_token", Json::from(self.refresh_token.clone())),
            ("token_type", Json::from(self.token_type.clone())),
            ("expires_at", Json::from(self.expires_at.clone())),
            (
                "refresh_expires_at",
                Json::from(self.refresh_expires_at.clone()),
            ),
            ("expires_in", Json::from(self.expires_in)),
            ("refresh_expires_in", Json::from(self.refresh_expires_in)),
            ("client_id", Json::from(self.client_id.clone())),
            ("client_secret", Json::from(self.client_secret.clone())),
            (
                "external_account_id",
                Json::from(self.external_account_id.clone()),
            ),
            (
                "scopes",
                Json::Array(self.scopes.iter().map(Json::string).collect()),
            ),
        ])
    }

    pub fn to_secret_string(&self) -> String {
        self.to_json().to_string()
    }

    pub fn access_token(&self) -> Result<&str, super::PublishError> {
        if self.access_token.is_empty() {
            return Err(super::PublishError::auth(
                "token_missing",
                "the stored platform token has no access token; reconnect the account",
            ));
        }
        Ok(&self.access_token)
    }

    pub fn refresh_token(&self) -> Result<&str, super::PublishError> {
        self.refresh_token
            .as_deref()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                super::PublishError::auth(
                    "refresh_token_missing",
                    "the stored platform token has no refresh token; reconnect the account",
                )
            })
    }
}
