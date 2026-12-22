//! Where a ChatGPT sign-in lives. Tokens (access, refresh, ID token) are one
//! secret in the OS keychain. The connection record beside the app data holds
//! only what is safe in a file: the issued client ID, the host ID, the
//! verified identity, granted scopes and timestamps. No token ever enters it.

use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::provider::CredentialStore;
use crate::supervisor::paths;

use super::config::{PLAN_SCOPE, credential_ref};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenSet {
    pub access_token: String,
    pub refresh_token: String,
    pub id_token: String,
    pub token_type: String,
    pub expires_at: u64,
    pub scopes: Vec<String>,
    pub saved_at: u64,
}

impl TokenSet {
    pub fn plan_usage(&self) -> bool {
        self.scopes.iter().any(|scope| scope == PLAN_SCOPE)
    }

    fn to_json(&self) -> Json {
        Json::object(vec![
            ("access_token", Json::string(&self.access_token)),
            ("refresh_token", Json::string(&self.refresh_token)),
            ("id_token", Json::string(&self.id_token)),
            ("token_type", Json::string(&self.token_type)),
            ("expires_at", Json::from(self.expires_at)),
            ("scopes", strings(&self.scopes)),
            ("saved_at", Json::from(self.saved_at)),
        ])
    }

    fn from_json(value: &Json) -> Result<Self, String> {
        let text = |name: &str| {
            value
                .get(name)
                .and_then(Json::as_str)
                .map(str::to_string)
                .ok_or_else(|| format!("stored ChatGPT sign-in has no {name}"))
        };
        let number = |name: &str| value.get(name).and_then(Json::as_u64).unwrap_or(0);
        Ok(Self {
            access_token: text("access_token")?,
            refresh_token: text("refresh_token")?,
            id_token: text("id_token")?,
            token_type: text("token_type").unwrap_or_else(|_| "Bearer".to_string()),
            expires_at: number("expires_at"),
            scopes: string_list(value.get("scopes")),
            saved_at: number("saved_at"),
        })
    }
}

pub fn load_tokens(credentials: &dyn CredentialStore) -> Result<Option<TokenSet>, String> {
    let Ok(text) = credentials.chatgpt_tokens_resolve(&credential_ref()) else {
        return Ok(None);
    };
    let value = json::parse(&text).map_err(|_| "stored ChatGPT sign-in is not JSON".to_string())?;
    TokenSet::from_json(&value).map(Some)
}

pub fn save_tokens(credentials: &dyn CredentialStore, tokens: &TokenSet) -> Result<(), String> {
    credentials.chatgpt_tokens_store(&credential_ref(), &tokens.to_json().to_string())
}

pub fn clear_tokens(credentials: &dyn CredentialStore) -> Result<(), String> {
    credentials
        .chatgpt_tokens_remove(&credential_ref())
        .map(|_| ())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub client_id: Option<String>,
    pub host_id: Option<String>,
    pub issuer: Option<String>,
    pub subject: Option<String>,
    pub email: Option<String>,
    pub scopes: Vec<String>,
    pub connected_at: Option<u64>,
    pub refreshed_at: Option<u64>,
    pub signed_out_at: Option<u64>,
    pub signed_out_reason: Option<String>,
}

impl Record {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("provider", Json::string(super::config::PROVIDER_ID)),
            ("client_id", Json::from(self.client_id.clone())),
            ("ext_agent_host_id", Json::from(self.host_id.clone())),
            ("issuer", Json::from(self.issuer.clone())),
            ("subject", Json::from(self.subject.clone())),
            ("email", Json::from(self.email.clone())),
            ("scopes", strings(&self.scopes)),
            ("connected_at", Json::from(self.connected_at)),
            ("refreshed_at", Json::from(self.refreshed_at)),
            ("signed_out_at", Json::from(self.signed_out_at)),
            (
                "signed_out_reason",
                Json::from(self.signed_out_reason.clone()),
            ),
        ])
    }

    fn from_json(value: &Json) -> Self {
        let text = |name: &str| value.get(name).and_then(Json::as_str).map(str::to_string);
        let number = |name: &str| value.get(name).and_then(Json::as_u64);
        Self {
            client_id: text("client_id"),
            host_id: text("ext_agent_host_id"),
            issuer: text("issuer"),
            subject: text("subject"),
            email: text("email"),
            scopes: string_list(value.get("scopes")),
            connected_at: number("connected_at"),
            refreshed_at: number("refreshed_at"),
            signed_out_at: number("signed_out_at"),
            signed_out_reason: text("signed_out_reason"),
        }
    }
}

pub fn record_path(app_data: &Path) -> PathBuf {
    app_data.join("subscriptions").join("chatgpt.json")
}

pub fn load_record(app_data: &Path) -> Result<Record, String> {
    let path = record_path(app_data);
    match std::fs::read_to_string(&path) {
        Ok(text) => json::parse(&text)
            .map(|value| Record::from_json(&value))
            .map_err(|error| format!("cannot read {}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Record::default()),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

pub fn save_record(app_data: &Path, record: &Record) -> Result<(), String> {
    let path = record_path(app_data);
    paths::write_atomic(&path, &format!("{}\n", record.to_json()))
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

pub fn now() -> u64 {
    u64::try_from(crate::time::unix_millis() / 1000).unwrap_or(u64::MAX)
}

fn strings(values: &[String]) -> Json {
    Json::Array(values.iter().map(Json::string).collect())
}

fn string_list(value: Option<&Json>) -> Vec<String> {
    value
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Json::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub fn split_scopes(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_string).collect()
}
