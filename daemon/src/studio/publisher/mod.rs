//! Hutch-native social publishing seam. Each approved upstream protocol is a
//! stateless adapter behind `SocialPublisher`; `DryRun` and `ExportBundle`
//! make planning, tests and offline posting work without credentials.

mod dry_run;
mod export_bundle;
mod http_util;
mod instagram;
mod tiktok;
mod token;
mod youtube;

pub use export_bundle::write_bundle;
pub use token::TokenBundle;

use std::path::Path;

use crate::json::Json;
use crate::provider::HttpTransport;
use crate::studio::platform::{AdapterKind, Platform};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptStatus {
    Published,
    DraftedInApp,
}

impl ReceiptStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Published => "published",
            Self::DraftedInApp => "drafted_in_app",
        }
    }
}

#[derive(Clone, Debug)]
pub struct PublishReceipt {
    pub publish_id: String,
    pub post_url: Option<String>,
    pub status: ReceiptStatus,
    pub metadata: Json,
}

impl PublishReceipt {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("publish_id", Json::string(&self.publish_id)),
            ("post_url", Json::from(self.post_url.clone())),
            ("status", Json::string(self.status.as_str())),
            ("metadata", self.metadata.clone()),
        ])
    }

    pub fn from_json(value: &Json) -> Option<Self> {
        let status = match value.get("status").and_then(Json::as_str)? {
            "published" => ReceiptStatus::Published,
            "drafted_in_app" => ReceiptStatus::DraftedInApp,
            _ => return None,
        };
        Some(Self {
            publish_id: value.get("publish_id").and_then(Json::as_str)?.to_string(),
            post_url: value
                .get("post_url")
                .and_then(Json::as_str)
                .map(str::to_string),
            status,
            metadata: value.get("metadata").cloned().unwrap_or(Json::Null),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublishErrorKind {
    RateLimited,
    Transient,
    AuthRequired,
    Permanent,
    InvalidRequest,
    StagingRequired,
}

#[derive(Clone, Debug)]
pub struct PublishError {
    pub kind: PublishErrorKind,
    pub code: String,
    pub message: String,
    pub retry_after_seconds: Option<u64>,
}

impl PublishError {
    pub fn new(kind: PublishErrorKind, code: &str, message: impl Into<String>) -> Self {
        Self {
            kind,
            code: code.to_string(),
            message: message.into(),
            retry_after_seconds: None,
        }
    }

    pub fn auth(code: &str, message: impl Into<String>) -> Self {
        Self::new(PublishErrorKind::AuthRequired, code, message)
    }

    pub fn invalid(code: &str, message: impl Into<String>) -> Self {
        Self::new(PublishErrorKind::InvalidRequest, code, message)
    }

    pub fn retryable(&self) -> bool {
        matches!(
            self.kind,
            PublishErrorKind::RateLimited | PublishErrorKind::Transient
        )
    }

    pub fn kind_str(&self) -> &'static str {
        match self.kind {
            PublishErrorKind::RateLimited => "rate_limited",
            PublishErrorKind::Transient => "transient",
            PublishErrorKind::AuthRequired => "auth_required",
            PublishErrorKind::Permanent => "permanent",
            PublishErrorKind::InvalidRequest => "invalid_request",
            PublishErrorKind::StagingRequired => "staging_required",
        }
    }
}

pub struct PublisherAccount {
    pub account_id: String,
    pub platform: String,
    pub handle: Option<String>,
    pub external_account_id: Option<String>,
    pub token: Option<TokenBundle>,
}

pub struct PublishRequest<'a> {
    pub plan_id: &'a str,
    pub item_id: &'a str,
    pub platform: Platform,
    pub publish_mode: &'a str,
    pub idempotency_key: &'a str,
    pub copy: &'a Json,
    pub media: Option<&'a Json>,
    pub workspace: &'a Path,
    pub app_data: &'a Path,
    pub scheduled_for: Option<&'a str>,
    pub account: Option<&'a PublisherAccount>,
}

pub trait SocialPublisher: Send + Sync {
    fn id(&self) -> &'static str;

    fn validate_variant(&self, item: &Json) -> Vec<crate::studio::platform::Violation> {
        crate::studio::platform::validate_item(item)
    }

    fn publish(
        &self,
        request: &PublishRequest<'_>,
        transport: &dyn HttpTransport,
    ) -> Result<PublishReceipt, PublishError>;

    fn poll_status(
        &self,
        publish_id: &str,
        account: Option<&PublisherAccount>,
        transport: &dyn HttpTransport,
    ) -> Result<Json, PublishError>;

    fn refresh_auth(
        &self,
        token: &TokenBundle,
        transport: &dyn HttpTransport,
    ) -> Result<TokenBundle, PublishError>;

    fn revoke(
        &self,
        token: &TokenBundle,
        transport: &dyn HttpTransport,
    ) -> Result<(), PublishError>;
}

static DRY_RUN: dry_run::DryRunPublisher = dry_run::DryRunPublisher;
static EXPORT_BUNDLE: export_bundle::ExportBundlePublisher = export_bundle::ExportBundlePublisher;
static YOUTUBE: youtube::YouTubePublisher = youtube::YouTubePublisher;
static INSTAGRAM: instagram::InstagramPublisher = instagram::InstagramPublisher;
static TIKTOK: tiktok::TikTokPublisher = tiktok::TikTokPublisher;

pub fn select_publisher(
    platform: Platform,
    publish_mode: &str,
) -> Result<&'static dyn SocialPublisher, PublishError> {
    match publish_mode {
        "dry_run" => Ok(&DRY_RUN),
        "export" => Ok(&EXPORT_BUNDLE),
        "direct" | "inbox" => match platform.spec().adapter {
            AdapterKind::YouTube => Ok(&YOUTUBE),
            AdapterKind::Instagram => Ok(&INSTAGRAM),
            AdapterKind::TikTok => Ok(&TIKTOK),
            AdapterKind::Text => Err(PublishError::invalid(
                "adapter_unavailable",
                format!(
                    "{} has no approved direct adapter; use dry_run or export",
                    platform.as_str()
                ),
            )),
        },
        other => Err(PublishError::invalid(
            "invalid_publish_mode",
            format!("publish_mode {other} is not supported"),
        )),
    }
}

pub fn adapter_for_platform_name(
    platform: &str,
) -> Result<&'static dyn SocialPublisher, PublishError> {
    match platform {
        "youtube" => Ok(&YOUTUBE),
        "instagram" => Ok(&INSTAGRAM),
        "tiktok" => Ok(&TIKTOK),
        _ => Err(PublishError::invalid(
            "adapter_unavailable",
            format!("no direct adapter for platform {platform}"),
        )),
    }
}

pub use http_util::{adapter_error, bearer_headers, form_post, header_value};
