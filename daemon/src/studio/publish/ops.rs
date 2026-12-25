//! Publish helpers: account context, idempotency ledger, success finalization
//! and scrubbed failure backoff persistence.

use crate::json::Json;
use crate::studio::publisher::{PublishError, PublishErrorKind, PublishReceipt, PublisherAccount};
use crate::studio::util::{RouteError, add_seconds, error};
use crate::studio::{StudioService, accounts, model, store};

use super::{backoff_seconds, max_attempts};

pub(super) fn replay_response(item: &Json) -> Json {
    let mut response = item.clone();
    crate::studio::util::set(&mut response, "idempotent_replay", Json::from(true));
    response
}

pub(super) fn with_basis(item: &Json, basis: &str, approval_id: Option<&str>) -> Json {
    let mut response = item.clone();
    crate::studio::util::set(&mut response, "safety_basis", Json::string(basis));
    crate::studio::util::set(
        &mut response,
        "approval_id",
        approval_id.map(Json::string).unwrap_or(Json::Null),
    );
    response
}

pub(super) fn next_attempts(item: &Json) -> u64 {
    item.get("provider")
        .and_then(|p| p.get("attempts"))
        .and_then(Json::as_u64)
        .unwrap_or(0)
        + 1
}

pub(super) fn build_account(
    service: &StudioService,
    item: &Json,
    mode: &str,
    now_epoch: i64,
) -> Result<Option<PublisherAccount>, PublishError> {
    let Some(account_id) = item.get("account_id").and_then(Json::as_str) else {
        if matches!(mode, "direct" | "inbox") {
            return Err(PublishError::auth(
                "account_required",
                "direct or inbox publishing needs a connected account",
            ));
        }
        return Ok(None);
    };
    let account = accounts::ensure_fresh_for_publish(service, account_id, now_epoch)
        .map_err(refresh_error)?;
    if account.get("reauth_required").and_then(Json::as_bool) == Some(true) {
        return Err(PublishError::auth(
            "reauth_required",
            "the connected account needs to be reconnected before publishing",
        ));
    }
    let platform_group = account.get("platform").and_then(Json::as_str).unwrap_or("");
    if !account_matches_platform(item, platform_group) {
        return Err(PublishError::invalid(
            "account_platform_mismatch",
            "the selected account belongs to a different platform",
        ));
    }
    let token = accounts::load_token(service, &account)
        .map_err(|(_, code, message)| PublishError::auth(&code, message))?;
    Ok(Some(PublisherAccount {
        account_id: account_id.to_string(),
        platform: platform_group.to_string(),
        handle: account
            .get("handle")
            .and_then(Json::as_str)
            .map(str::to_string),
        external_account_id: account
            .get("external_account_id")
            .and_then(Json::as_str)
            .map(str::to_string),
        token,
    }))
}

fn refresh_error((_, code, message): RouteError) -> PublishError {
    match code.as_str() {
        "rate_limited" => PublishError::new(PublishErrorKind::RateLimited, &code, message),
        "provider_unavailable" => PublishError::new(PublishErrorKind::Transient, &code, message),
        _ => PublishError::auth(&code, message),
    }
}

fn account_matches_platform(item: &Json, platform_group: &str) -> bool {
    let item_platform = item.get("platform").and_then(Json::as_str).unwrap_or("");
    let expected = match item_platform {
        "youtube_long" | "youtube_short" => "youtube",
        "instagram_reel" | "instagram_carousel" | "instagram_image" => "instagram",
        "tiktok_video" | "tiktok_carousel" => "tiktok",
        _ => return true,
    };
    platform_group == expected
}

pub(super) fn mark_publishing(item: &mut Json, key: &str, attempts: u64, now: &str) {
    model::set_state(item, "publishing");
    if let Some(provider) = item.get_mut("provider") {
        crate::studio::util::set(provider, "idempotency_key", Json::string(key));
        crate::studio::util::set(provider, "attempts", Json::from(attempts));
        crate::studio::util::set(provider, "last_attempt_at", Json::string(now));
        crate::studio::util::set(provider, "next_attempt_at", Json::Null);
    }
    crate::studio::util::set(item, "updated_at", Json::string(now));
}

pub(super) fn replace_and_save(
    service: &StudioService,
    plan: &mut Json,
    item: &Json,
    now: &str,
) -> Result<(), RouteError> {
    model::replace_item(plan, item.clone());
    model::update_plan_timestamp(plan, now);
    store::save_plan(&service.app_data, plan)?;
    service.notify_changed();
    Ok(())
}

pub(super) fn scrub_receipt(
    service: &StudioService,
    mut receipt: PublishReceipt,
) -> PublishReceipt {
    receipt.post_url = receipt.post_url.map(|url| service.scrub_text(&url));
    receipt.publish_id = service.scrub_text(&receipt.publish_id);
    receipt.metadata = service.scrubber.scrub_json(&receipt.metadata);
    receipt
}

pub(super) fn ledger_receipt(ledger: &Json, key: &str) -> Option<PublishReceipt> {
    let entry = ledger.get(key)?;
    PublishReceipt::from_json(entry.get("receipt")?)
}

pub(super) fn ledger_put(
    ledger: &mut Json,
    key: &str,
    receipt: &PublishReceipt,
    plan_id: &str,
    item_id: &str,
    now: &str,
) {
    let entry = Json::object(vec![
        ("receipt", receipt.to_json()),
        ("plan_id", Json::string(plan_id)),
        ("item_id", Json::string(item_id)),
        ("at", Json::string(now)),
    ]);
    crate::studio::util::set(ledger, key, entry);
}

pub(super) fn finalize_success(
    service: &StudioService,
    plan: &mut Json,
    item: &mut Json,
    receipt: &PublishReceipt,
    now: &str,
) -> Result<(), RouteError> {
    model::set_state(item, receipt.status.as_str());
    if let Some(provider) = item.get_mut("provider") {
        crate::studio::util::set(provider, "publish_id", Json::string(&receipt.publish_id));
        crate::studio::util::set(
            provider,
            "post_url",
            receipt
                .post_url
                .clone()
                .map(Json::string)
                .unwrap_or(Json::Null),
        );
        crate::studio::util::set(provider, "last_error", Json::Null);
        crate::studio::util::set(provider, "next_attempt_at", Json::Null);
        crate::studio::util::set(provider, "published_at", Json::string(now));
        if !matches!(receipt.metadata, Json::Null) {
            crate::studio::util::set(provider, "metadata", receipt.metadata.clone());
            if let Some(handoff) = receipt.metadata.get("handoff") {
                crate::studio::util::set(provider, "guidance", handoff.clone());
            }
        }
    }
    crate::studio::util::set(item, "updated_at", Json::string(now));
    replace_and_save(service, plan, item, now)?;
    let plan_id = plan.get("plan_id").and_then(Json::as_str).unwrap_or("");
    let item_id = item.get("item_id").and_then(Json::as_str).unwrap_or("");
    let _ = store::record_event(
        &service.store,
        plan_id,
        item_id,
        receipt.status.as_str(),
        Json::object(vec![
            ("receipt", receipt.to_json()),
            (
                "idempotency_key",
                item.get("provider")
                    .and_then(|p| p.get("idempotency_key"))
                    .cloned()
                    .unwrap_or(Json::Null),
            ),
        ]),
    );
    service.log(&format!(
        "published {plan_id}/{item_id} as {} via {}",
        receipt.status.as_str(),
        receipt.publish_id
    ));
    Ok(())
}

pub(super) fn record_failure(
    service: &StudioService,
    plan: &mut Json,
    item: &mut Json,
    key: &str,
    failure: PublishError,
    now: &str,
) -> RouteError {
    let message = service.scrub_text(&failure.message);
    let attempts = item
        .get("provider")
        .and_then(|p| p.get("attempts"))
        .and_then(Json::as_u64)
        .unwrap_or(1);
    if failure.kind == PublishErrorKind::AuthRequired
        && let Some(account_id) = item.get("account_id").and_then(Json::as_str)
    {
        accounts::mark_reauth(service, account_id, &message, now);
    }
    let retryable = failure.retryable() && attempts < max_attempts();
    let next_attempt = retry_next(now, attempts, &failure, retryable);
    apply_failure(item, key, &failure, &message, now, retryable, next_attempt);
    let _ = replace_and_save(service, plan, item, now);
    let plan_id = plan.get("plan_id").and_then(Json::as_str).unwrap_or("");
    let item_id = item.get("item_id").and_then(Json::as_str).unwrap_or("");
    let _ = store::record_event(
        &service.store,
        plan_id,
        item_id,
        "failed",
        Json::object(vec![
            ("code", Json::string(&failure.code)),
            ("kind", Json::string(failure.kind_str())),
            ("message", Json::string(&message)),
            ("retryable", Json::from(retryable)),
            ("attempts", Json::from(attempts)),
        ]),
    );
    service.log(&format!(
        "publish failed {plan_id}/{item_id}: {} {}",
        failure.code, message
    ));
    let (status, code) = failure_status(failure.kind);
    error(status, code, message)
}

fn retry_next(now: &str, attempts: u64, failure: &PublishError, retryable: bool) -> Option<String> {
    if !retryable {
        return None;
    }
    add_seconds(now, backoff_seconds(attempts, failure.retry_after_seconds))
}

fn apply_failure(
    item: &mut Json,
    key: &str,
    failure: &PublishError,
    message: &str,
    now: &str,
    retryable: bool,
    next_attempt: Option<String>,
) {
    model::set_state(item, "failed");
    if let Some(provider) = item.get_mut("provider") {
        crate::studio::util::set(provider, "idempotency_key", Json::string(key));
        crate::studio::util::set(provider, "last_attempt_at", Json::string(now));
        crate::studio::util::set(
            provider,
            "next_attempt_at",
            next_attempt.map(Json::string).unwrap_or(Json::Null),
        );
        let last_error = Json::object(vec![
            ("code", Json::string(&failure.code)),
            ("kind", Json::string(failure.kind_str())),
            ("message", Json::string(message)),
            ("retryable", Json::from(retryable)),
            (
                "retry_after_seconds",
                Json::from(failure.retry_after_seconds),
            ),
        ]);
        crate::studio::util::set(provider, "last_error", last_error);
    }
    crate::studio::util::set(item, "updated_at", Json::string(now));
}

fn failure_status(kind: PublishErrorKind) -> (u16, &'static str) {
    match kind {
        PublishErrorKind::RateLimited => (429, "rate_limited"),
        PublishErrorKind::Transient => (502, "publish_failed"),
        PublishErrorKind::AuthRequired => (401, "reauth_required"),
        PublishErrorKind::Permanent => (422, "publish_rejected"),
        PublishErrorKind::InvalidRequest => (422, "publish_invalid"),
        PublishErrorKind::StagingRequired => (422, "staging_required"),
    }
}
