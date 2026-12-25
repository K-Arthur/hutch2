//! Safe publishing engine: approval gate, explicit auto-publish rules,
//! content-hash binding, persistent idempotency ledger, exponential backoff and
//! scrubbed error persistence. Every dispatch writes the `publishing` state
//! and idempotency key to disk before the adapter runs.

mod ops;

use crate::json::Json;
use crate::studio::platform::Platform;
use crate::studio::publisher::{
    self, PublishError, PublishReceipt, PublishRequest, PublisherAccount,
};
use crate::studio::util::{
    RouteError, bad_request, conflict, error, not_found, parse_utc, reject_unknown,
};
use crate::studio::{StudioService, model, staging, store};

const MAX_PUBLISH_ATTEMPTS: u64 = 5;
const BACKOFF_BASE_SECONDS: u64 = 30;
const BACKOFF_MAX_SECONDS: u64 = 3600;
const BACKOFF_HARD_MAX: u64 = 86_400;

/// Delay before retrying a retryable failure. Monotonic exponential doubling
/// from 30 s, capped at one hour unless the provider gave a longer hint.
pub fn backoff_seconds(attempts: u64, retry_after: Option<u64>) -> u64 {
    let shift = attempts.saturating_sub(1).min(20);
    let exp = BACKOFF_BASE_SECONDS
        .saturating_mul(1u64 << shift)
        .min(BACKOFF_MAX_SECONDS);
    exp.max(retry_after.unwrap_or(0)).min(BACKOFF_HARD_MAX)
}

struct AdapterCall<'a> {
    plan_id: &'a str,
    item_id: &'a str,
    platform: Platform,
    mode: &'a str,
    key: &'a str,
    item: &'a Json,
    account: Option<&'a PublisherAccount>,
    scheduled_for: Option<&'a str>,
}

impl StudioService {
    pub fn publish_item(
        &self,
        plan_id: &str,
        item_id: &str,
        body: &Json,
    ) -> Result<Json, RouteError> {
        reject_unknown(body, &[], "publish request")?;
        let now = crate::time::now_rfc3339();
        let now_epoch = parse_utc(&now).map_err(|message| error(500, "clock_error", message))?;
        self.publish_item_locked(plan_id, item_id, &now, now_epoch)
    }

    pub(crate) fn publish_item_locked(
        &self,
        plan_id: &str,
        item_id: &str,
        now: &str,
        now_epoch: i64,
    ) -> Result<Json, RouteError> {
        let (mut plan, mut item) = self.load_publish_target(plan_id, item_id)?;
        if let Some(replay) = ensure_publishable(&item)? {
            return Ok(replay);
        }
        let (basis, approval_id) = publish_gate(&plan, &item, now)?;
        let platform = item_platform(&item)?;
        let mode = publish_mode_of(&item);
        let publisher = publisher::select_publisher(platform, &mode)
            .map_err(|failure| error(422, &failure.code, failure.message))?;
        let key = idempotency_key(&plan, &item, platform);
        let mut ledger = store::load_ledger(&self.app_data)?;
        if let Some(receipt) = ops::ledger_receipt(&ledger, &key) {
            ops::finalize_success(self, &mut plan, &mut item, &receipt, now)?;
            return Ok(ops::replay_response(&item));
        }
        let account = match ops::build_account(self, &item, &mode, now_epoch) {
            Ok(account) => account,
            Err(failure) => {
                return Err(ops::record_failure(
                    self, &mut plan, &mut item, &key, failure, now,
                ));
            }
        };
        let attempts = ops::next_attempts(&item);
        ops::mark_publishing(&mut item, &key, attempts, now);
        ops::replace_and_save(self, &mut plan, &item, now)?;
        let call = AdapterCall {
            plan_id,
            item_id,
            platform,
            mode: &mode,
            key: &key,
            item: &item,
            account: account.as_ref(),
            scheduled_for: future_slot(&item, now_epoch),
        };
        match dispatch_adapter(self, publisher, &call) {
            Ok(receipt) => {
                let receipt = ops::scrub_receipt(self, receipt);
                ops::ledger_put(&mut ledger, &key, &receipt, plan_id, item_id, now);
                store::save_ledger(&self.app_data, &ledger)?;
                ops::finalize_success(self, &mut plan, &mut item, &receipt, now)?;
                Ok(ops::with_basis(&item, &basis, approval_id.as_deref()))
            }
            Err(failure) => Err(ops::record_failure(
                self, &mut plan, &mut item, &key, failure, now,
            )),
        }
    }

    fn load_publish_target(
        &self,
        plan_id: &str,
        item_id: &str,
    ) -> Result<(Json, Json), RouteError> {
        let plan = store::load_plan(&self.app_data, plan_id)?;
        let item = model::find_item(&plan, item_id)
            .cloned()
            .ok_or_else(|| not_found("item_not_found", format!("item {item_id} does not exist")))?;
        Ok((plan, item))
    }
}

fn ensure_publishable(item: &Json) -> Result<Option<Json>, RouteError> {
    let state = model::item_state(item);
    if matches!(state, "published" | "drafted_in_app") {
        return Ok(Some(ops::replay_response(item)));
    }
    if !matches!(state, "scheduled" | "failed" | "publishing") {
        return Err(conflict(
            "invalid_state",
            format!("publish requires scheduled state; item is {state}"),
        ));
    }
    Ok(None)
}

fn publish_mode_of(item: &Json) -> String {
    item.get("publish_mode")
        .and_then(Json::as_str)
        .unwrap_or("dry_run")
        .to_string()
}

fn dispatch_adapter(
    service: &StudioService,
    publisher: &'static dyn publisher::SocialPublisher,
    call: &AdapterCall<'_>,
) -> Result<PublishReceipt, PublishError> {
    let copy = call.item.get("copy").cloned().unwrap_or(Json::Null);
    let staged = if call.mode == "direct" {
        staging::stage_for_publish(service, call.platform, call.item.get("media"))?
    } else {
        None
    };
    let request = PublishRequest {
        plan_id: call.plan_id,
        item_id: call.item_id,
        platform: call.platform,
        publish_mode: call.mode,
        idempotency_key: call.key,
        copy: &copy,
        media: staged
            .as_ref()
            .map(|item| &item.media)
            .or_else(|| call.item.get("media")),
        workspace: &service.workspace,
        app_data: &service.app_data,
        scheduled_for: call.scheduled_for,
        account: call.account,
    };
    let result = publisher.publish(&request, service.transport.as_ref());
    let Some(staged) = staged else {
        return result;
    };
    let cleanup = staging::release(service, &staged);
    result.map(|mut receipt| {
        crate::studio::util::set(&mut receipt.metadata, "staging", cleanup);
        receipt
    })
}

fn item_platform(item: &Json) -> Result<Platform, RouteError> {
    let name = item.get("platform").and_then(Json::as_str).unwrap_or("");
    Platform::parse(name).ok_or_else(|| bad_request("invalid_platform", "item platform is unknown"))
}

fn publish_gate(
    plan: &Json,
    item: &Json,
    now: &str,
) -> Result<(String, Option<String>), RouteError> {
    if model::approval_bound(item) {
        let approval_id = item
            .get("approval")
            .and_then(|a| a.get("approval_id"))
            .and_then(Json::as_str)
            .map(str::to_string);
        return Ok(("approval".to_string(), approval_id));
    }
    if auto_publish_matches(plan, item, now) {
        return Ok(("auto_publish_rule".to_string(), None));
    }
    Err(conflict(
        "publish_not_approved",
        "publishing requires approval bound to the content hash or an explicit auto-publish rule",
    ))
}

pub(crate) fn auto_publish_matches(plan: &Json, item: &Json, now: &str) -> bool {
    let Some(auto) = plan.get("auto_publish") else {
        return false;
    };
    if auto.get("enabled").and_then(Json::as_bool) != Some(true) {
        return false;
    }
    let platform = item.get("platform").and_then(Json::as_str).unwrap_or("");
    let platform_ok = auto
        .get("platforms")
        .and_then(Json::as_array)
        .is_some_and(|items| items.iter().any(|value| value.as_str() == Some(platform)));
    if !platform_ok || !auto_account_allowed(auto, item) {
        return false;
    }
    let max = auto.get("max_per_day").and_then(Json::as_u64).unwrap_or(0);
    if max == 0 {
        return false;
    }
    count_published_today(plan, item, now) < max
}

fn auto_account_allowed(auto: &Json, item: &Json) -> bool {
    let account_id = item.get("account_id").and_then(Json::as_str);
    let Some(list) = auto.get("account_ids").and_then(Json::as_array) else {
        return true;
    };
    if list.is_empty() {
        return true;
    }
    account_id.is_some_and(|id| list.iter().any(|value| value.as_str() == Some(id)))
}

fn count_published_today(plan: &Json, item: &Json, now: &str) -> u64 {
    let Ok(now_epoch) = parse_utc(now) else {
        return 0;
    };
    let timezone = item.get("timezone").and_then(Json::as_str).unwrap_or("UTC");
    let today = crate::studio::schedule_time::local_day_key(now_epoch, timezone);
    let item_id = item.get("item_id").and_then(Json::as_str).unwrap_or("");
    plan.get("items")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter(|candidate| candidate.get("item_id").and_then(Json::as_str) != Some(item_id))
        .filter(|candidate| matches!(model::item_state(candidate), "published" | "drafted_in_app"))
        .filter(|candidate| {
            candidate
                .get("provider")
                .and_then(|p| p.get("published_at"))
                .and_then(Json::as_str)
                .and_then(|stamp| parse_utc(stamp).ok())
                .is_some_and(|epoch| {
                    crate::studio::schedule_time::local_day_key(epoch, timezone) == today
                })
        })
        .count() as u64
}

fn idempotency_key(plan: &Json, item: &Json, platform: Platform) -> String {
    if let Some(existing) = item
        .get("provider")
        .and_then(|p| p.get("idempotency_key"))
        .and_then(Json::as_str)
        .filter(|value| !value.is_empty())
    {
        return existing.to_string();
    }
    let plan_id = plan.get("plan_id").and_then(Json::as_str).unwrap_or("");
    let item_id = item.get("item_id").and_then(Json::as_str).unwrap_or("");
    let hash = model::compute_content_hash(item);
    let account = item.get("account_id").and_then(Json::as_str).unwrap_or("");
    let slot = item
        .get("scheduled_for")
        .and_then(Json::as_str)
        .unwrap_or("");
    let mode = item
        .get("publish_mode")
        .and_then(Json::as_str)
        .unwrap_or("");
    let stable = format!(
        "{plan_id}|{item_id}|{hash}|{account}|{slot}|{mode}|{}",
        platform.as_str()
    );
    format!("st:{}", &crate::sha256::sha256_hex(stable.as_bytes())[..32])
}

fn future_slot(item: &Json, now_epoch: i64) -> Option<&str> {
    let slot = item.get("scheduled_for").and_then(Json::as_str)?;
    let epoch = parse_utc(slot).ok()?;
    if epoch > now_epoch { Some(slot) } else { None }
}

pub(crate) fn max_attempts() -> u64 {
    MAX_PUBLISH_ATTEMPTS
}
