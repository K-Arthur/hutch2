//! Built-in DryRun adapter: validates the variant and returns a deterministic
//! receipt derived from the idempotency key. It never touches credentials or
//! the network, so planning and dispatch tests work offline.

use crate::json::Json;
use crate::provider::HttpTransport;
use crate::sha256::sha256_hex;

use super::{
    PublishError, PublishReceipt, PublishRequest, ReceiptStatus, SocialPublisher, TokenBundle,
};

pub struct DryRunPublisher;

impl SocialPublisher for DryRunPublisher {
    fn id(&self) -> &'static str {
        "dry_run"
    }

    fn publish(
        &self,
        request: &PublishRequest<'_>,
        _transport: &dyn HttpTransport,
    ) -> Result<PublishReceipt, PublishError> {
        let violations = crate::studio::platform::validate_item(&item_view(request));
        if !violations.is_empty() {
            return Err(PublishError::invalid(
                "constraint_violation",
                format!(
                    "variant violates {} platform constraints",
                    request.platform.as_str()
                ),
            ));
        }
        let digest = sha256_hex(
            format!(
                "dry_run:{}:{}",
                request.platform.as_str(),
                request.idempotency_key
            )
            .as_bytes(),
        );
        let publish_id = format!("dryrun-{}", &digest[..16]);
        Ok(PublishReceipt {
            publish_id,
            post_url: None,
            status: ReceiptStatus::Published,
            metadata: Json::object(vec![
                ("dry_run", Json::from(true)),
                ("platform", Json::string(request.platform.as_str())),
                ("idempotency_key", Json::string(request.idempotency_key)),
                ("bytes_uploaded", Json::from(0)),
            ]),
        })
    }

    fn poll_status(
        &self,
        publish_id: &str,
        _account: Option<&super::PublisherAccount>,
        _transport: &dyn HttpTransport,
    ) -> Result<Json, PublishError> {
        Ok(Json::object(vec![
            ("publish_id", Json::string(publish_id)),
            ("status", Json::string("published")),
            ("dry_run", Json::from(true)),
        ]))
    }

    fn refresh_auth(
        &self,
        token: &TokenBundle,
        _transport: &dyn HttpTransport,
    ) -> Result<TokenBundle, PublishError> {
        Ok(token.clone())
    }

    fn revoke(
        &self,
        _token: &TokenBundle,
        _transport: &dyn HttpTransport,
    ) -> Result<(), PublishError> {
        Ok(())
    }
}

fn item_view(request: &PublishRequest<'_>) -> Json {
    Json::object(vec![
        ("platform", Json::string(request.platform.as_str())),
        ("copy", request.copy.clone()),
        ("media", request.media.cloned().unwrap_or(Json::Null)),
    ])
}
