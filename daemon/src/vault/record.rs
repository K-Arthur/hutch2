//! Vault record identity, ownership, kind and metadata validation.

use crate::json::Json;

use super::crypto::{self, Envelope};
use super::error::VaultError;
pub use super::record_validate::*;

pub const STORE_VERSION: &str = crate::versions::VAULT_STORE_VERSION;
pub const MAX_SECRET_BYTES: usize = 64 * 1024;
pub(super) const MAX_ID_LEN: usize = 64;
pub(super) const MAX_LABEL_LEN: usize = 128;

/// What kind of secret a record holds. The first eight kinds map one-to-one to
/// the existing credential allowlist families; the rest are generic Vault
/// credentials managed by the operator or a capability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretKind {
    ProviderKey,
    PlanKey,
    ChatGptTokens,
    FcmCredential,
    ChannelCredential,
    PlatformTokens,
    VideoGenKey,
    McpCredential,
    PublisherKey,
    MailCredential,
    ApiKey,
    OAuthClient,
    OAuthTokens,
    AccessToken,
    RefreshToken,
    IntegrationCredential,
    ServiceCredential,
    SshKey,
    Generic,
}

pub const ALL_KINDS: [SecretKind; 19] = [
    SecretKind::ProviderKey,
    SecretKind::PlanKey,
    SecretKind::ChatGptTokens,
    SecretKind::FcmCredential,
    SecretKind::ChannelCredential,
    SecretKind::PlatformTokens,
    SecretKind::VideoGenKey,
    SecretKind::McpCredential,
    SecretKind::PublisherKey,
    SecretKind::MailCredential,
    SecretKind::ApiKey,
    SecretKind::OAuthClient,
    SecretKind::OAuthTokens,
    SecretKind::AccessToken,
    SecretKind::RefreshToken,
    SecretKind::IntegrationCredential,
    SecretKind::ServiceCredential,
    SecretKind::SshKey,
    SecretKind::Generic,
];

impl SecretKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ProviderKey => "provider_key",
            Self::PlanKey => "plan_key",
            Self::ChatGptTokens => "chatgpt_tokens",
            Self::FcmCredential => "fcm_credential",
            Self::ChannelCredential => "channel_credential",
            Self::PlatformTokens => "platform_tokens",
            Self::VideoGenKey => "videogen_key",
            Self::McpCredential => "mcp_credential",
            Self::PublisherKey => "publisher_key",
            Self::MailCredential => "mail_credential",
            Self::ApiKey => "api_key",
            Self::OAuthClient => "oauth_client",
            Self::OAuthTokens => "oauth_tokens",
            Self::AccessToken => "access_token",
            Self::RefreshToken => "refresh_token",
            Self::IntegrationCredential => "integration_credential",
            Self::ServiceCredential => "service_credential",
            Self::SshKey => "ssh_key",
            Self::Generic => "generic",
        }
    }

    pub fn parse(value: &str) -> Result<Self, VaultError> {
        ALL_KINDS
            .iter()
            .copied()
            .find(|kind| kind.as_str() == value)
            .ok_or_else(|| VaultError::Invalid(format!("unknown vault secret kind {value}")))
    }

    /// The internal daemon service allowed to resolve records of this kind.
    /// Generic kinds have no implicit service and need an explicit grant or
    /// operator permission.
    pub fn service(&self) -> Option<&'static str> {
        match self {
            Self::ProviderKey => Some("provider"),
            Self::PlanKey => Some("plan"),
            Self::ChatGptTokens => Some("subscription"),
            Self::FcmCredential => Some("push"),
            Self::ChannelCredential => Some("channels"),
            Self::PlatformTokens => Some("studio"),
            Self::VideoGenKey => Some("videogen"),
            Self::McpCredential => Some("mcp"),
            Self::PublisherKey => Some("publisher"),
            Self::MailCredential => Some("mail"),
            _ => None,
        }
    }

    pub fn from_family(family: &str) -> Option<Self> {
        match family {
            "provider_key" => Some(Self::ProviderKey),
            "plan_key" => Some(Self::PlanKey),
            "chatgpt_tokens" => Some(Self::ChatGptTokens),
            "fcm_credential" => Some(Self::FcmCredential),
            "channel_credential" => Some(Self::ChannelCredential),
            "platform_tokens" => Some(Self::PlatformTokens),
            "videogen_key" => Some(Self::VideoGenKey),
            "mcp_credential" => Some(Self::McpCredential),
            "publisher_key" => Some(Self::PublisherKey),
            "mail_credential" => Some(Self::MailCredential),
            _ => None,
        }
    }
}

/// Who owns a record. The local user owns operator credentials; a bot owns its
/// own records and other bots cannot resolve them without an explicit grant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Owner {
    User,
    Bot(String),
}

impl Owner {
    pub fn parse(value: &str) -> Result<Self, VaultError> {
        if value == "user" {
            return Ok(Self::User);
        }
        let bot = value.strip_prefix("bot:").ok_or_else(|| {
            VaultError::Invalid("vault owner must be user or bot:<id>".to_string())
        })?;
        validate_bot_id(bot)?;
        Ok(Self::Bot(bot.to_string()))
    }

    pub fn as_str(&self) -> String {
        match self {
            Self::User => "user".to_string(),
            Self::Bot(id) => format!("bot:{id}"),
        }
    }

    pub fn scope_id(&self) -> String {
        match self {
            Self::User => "user".to_string(),
            Self::Bot(id) => format!("bot/{id}"),
        }
    }
}

/// One explicit share of a record to another bot or a named service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Grant {
    Bot(String),
    Service(String),
}

impl Grant {
    pub fn parse(value: &str) -> Result<Self, VaultError> {
        if let Some(bot) = value.strip_prefix("bot:") {
            validate_bot_id(bot)?;
            return Ok(Self::Bot(bot.to_string()));
        }
        if let Some(service) = value.strip_prefix("service:") {
            validate_service(service)?;
            return Ok(Self::Service(service.to_string()));
        }
        Err(VaultError::Invalid(
            "vault grant must be bot:<id> or service:<name>".to_string(),
        ))
    }

    pub fn as_str(&self) -> String {
        match self {
            Self::Bot(id) => format!("bot:{id}"),
            Self::Service(name) => format!("service:{name}"),
        }
    }
}

/// One stored secret record. The envelope is never included in metadata views.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretRecord {
    pub id: String,
    pub owner: Owner,
    pub label: String,
    pub kind: SecretKind,
    pub grants: Vec<Grant>,
    pub revoked: bool,
    pub expires_at: Option<u64>,
    pub created_at: u64,
    pub updated_at: u64,
    pub revision: u64,
    pub envelope: Envelope,
}

impl SecretRecord {
    pub fn reference(&self) -> String {
        match &self.owner {
            Owner::User => format!("vault:user/{}", self.id),
            Owner::Bot(bot) => format!("vault:bot/{bot}/{}", self.id),
        }
    }

    pub fn binding(&self) -> String {
        crypto::binding(
            &self.id,
            &self.owner.as_str(),
            self.kind.as_str(),
            self.revision,
        )
    }

    pub fn view(&self) -> Json {
        let grants = self
            .grants
            .iter()
            .map(|grant| Json::string(grant.as_str()))
            .collect();
        Json::object(vec![
            ("id", Json::string(&self.id)),
            ("reference", Json::string(self.reference())),
            ("owner", Json::string(self.owner.as_str())),
            ("label", Json::string(&self.label)),
            ("kind", Json::string(self.kind.as_str())),
            ("grants", Json::Array(grants)),
            ("revoked", Json::from(self.revoked)),
            (
                "expires_at",
                self.expires_at.map(Json::from).unwrap_or(Json::Null),
            ),
            ("created_at", Json::from(self.created_at)),
            ("updated_at", Json::from(self.updated_at)),
            ("revision", Json::from(self.revision)),
        ])
    }

    pub fn to_json(&self) -> Json {
        let mut entries = vec![
            ("id".to_string(), Json::string(&self.id)),
            ("owner".to_string(), Json::string(self.owner.as_str())),
            ("label".to_string(), Json::string(&self.label)),
            ("kind".to_string(), Json::string(self.kind.as_str())),
            (
                "grants".to_string(),
                Json::Array(
                    self.grants
                        .iter()
                        .map(|grant| Json::string(grant.as_str()))
                        .collect(),
                ),
            ),
            ("revoked".to_string(), Json::from(self.revoked)),
            (
                "expires_at".to_string(),
                self.expires_at.map(Json::from).unwrap_or(Json::Null),
            ),
            ("created_at".to_string(), Json::from(self.created_at)),
            ("updated_at".to_string(), Json::from(self.updated_at)),
            ("revision".to_string(), Json::from(self.revision)),
            ("envelope".to_string(), self.envelope.to_json()),
        ];
        entries.sort_by(|left, right| left.0.cmp(&right.0));
        Json::Object(entries)
    }

    pub fn from_json(value: &Json) -> Result<Self, VaultError> {
        let required = |name: &str| {
            value
                .get(name)
                .and_then(Json::as_str)
                .map(str::to_string)
                .ok_or_else(|| VaultError::Invalid("the vault record is malformed".to_string()))
        };
        let id = required("id")?;
        validate_id(&id)?;
        let owner = Owner::parse(&required("owner")?)?;
        let label = required("label")?;
        validate_label(&label)?;
        let kind = SecretKind::parse(&required("kind")?)?;
        let grants = value
            .get("grants")
            .and_then(Json::as_array)
            .unwrap_or(&[])
            .iter()
            .map(|item| {
                item.as_str()
                    .ok_or_else(|| {
                        VaultError::Invalid("the vault grants are malformed".to_string())
                    })
                    .and_then(Grant::parse)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let revoked = value
            .get("revoked")
            .and_then(Json::as_bool)
            .ok_or_else(|| VaultError::Invalid("the vault record is malformed".to_string()))?;
        let envelope = value
            .get("envelope")
            .ok_or_else(|| VaultError::Invalid("the vault record has no envelope".to_string()))?;
        let envelope = Envelope::from_json(envelope)?;
        Ok(Self {
            id,
            owner,
            label,
            kind,
            grants,
            revoked,
            expires_at: value.get("expires_at").and_then(Json::as_u64),
            created_at: value.get("created_at").and_then(Json::as_u64).unwrap_or(0),
            updated_at: value.get("updated_at").and_then(Json::as_u64).unwrap_or(0),
            revision: value.get("revision").and_then(Json::as_u64).unwrap_or(1),
            envelope,
        })
    }
}
