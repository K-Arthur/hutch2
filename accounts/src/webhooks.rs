//! Signed, idempotent Stripe webhook handling: the only path that changes
//! subscription entitlement.

use serde_json::Value;

use crate::plans;
use crate::store::{Account, ApiError, Store, StoreData};
use crate::stripe::{StripeConfig, verify_webhook_signature};

pub fn handle_webhook(
    store: &Store,
    stripe: Option<&StripeConfig>,
    signature: Option<&str>,
    payload: &[u8],
    now: u64,
) -> Result<Value, ApiError> {
    let event: Value = serde_json::from_slice(payload)
        .map_err(|_| ApiError::bad_request("the webhook payload is not JSON"))?;
    let event_id = event
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| ApiError::bad_request("the webhook event has no id"))?
        .to_string();
    let duplicate = store.read(|data| data.processed_events.contains(&event_id))?;
    if duplicate {
        return Ok(serde_json::json!({"received": true, "duplicate": true, "event_id": event_id}));
    }
    let secret = stripe
        .map(|config| config.webhook_secret.as_str())
        .ok_or_else(|| {
            ApiError::new(
                503,
                "webhook_not_configured",
                "Stripe webhooks are not configured",
            )
        })?;
    let header = signature
        .ok_or_else(|| ApiError::bad_request("the Stripe-Signature header is required"))?;
    verify_webhook_signature(secret, header, payload, now)
        .map_err(|message| ApiError::new(400, "invalid_signature", message))?;
    apply_event(store, stripe, &event, &event_id, now)?;
    Ok(serde_json::json!({"received": true, "duplicate": false, "event_id": event_id}))
}

fn apply_event(
    store: &Store,
    stripe: Option<&StripeConfig>,
    event: &Value,
    event_id: &str,
    now: u64,
) -> Result<(), ApiError> {
    let kind = event
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::bad_request("the webhook event has no type"))?
        .to_string();
    let object = event
        .get("data")
        .and_then(|data| data.get("object"))
        .ok_or_else(|| ApiError::bad_request("the webhook event has no object"))?;
    let period_end = object
        .get("current_period_end")
        .and_then(Value::as_u64)
        .or_else(|| {
            object
                .get("subscription")
                .and_then(Value::as_str)
                .and_then(|id| stripe.and_then(|config| config.fetch_subscription_period_end(id)))
        });
    store.with(|data| {
        let account_id = locate_account(data, object)?;
        let index = account_id
            .as_deref()
            .and_then(|id| data.accounts.iter().position(|account| account.id == id));
        if let Some(index) = index {
            let mut account = data.accounts.remove(index);
            let outcome = apply_transition(&mut account, data, &kind, object, period_end, now);
            data.accounts.push(account);
            outcome?;
        } else if matches!(kind.as_str(), "checkout.session.completed") {
            return Err(ApiError::not_found("the webhook names no known account"));
        }
        if !data.processed_events.iter().any(|id| id == event_id) {
            data.processed_events.push(event_id.to_string());
        }
        Ok(())
    })
}

fn apply_transition(
    account: &mut Account,
    data: &mut StoreData,
    kind: &str,
    object: &Value,
    period_end: Option<u64>,
    now: u64,
) -> Result<(), ApiError> {
    match kind {
        "checkout.session.completed" => complete_checkout(account, data, object, period_end, now),
        "invoice.paid" | "customer.subscription.created" => {
            let status = object
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("active");
            apply_subscription(account, status, period_end, object, now);
            Ok(())
        }
        "customer.subscription.updated" => {
            let status = object
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("inactive");
            apply_subscription(account, status, period_end, object, now);
            Ok(())
        }
        "customer.subscription.deleted" => {
            account.status = "canceled".to_string();
            account.stopped_at = Some(now);
            account.stop_reason = Some("canceled".to_string());
            account.updated_at = now;
            Ok(())
        }
        "invoice.payment_failed" => {
            account.status = "past_due".to_string();
            account.stopped_at = Some(now);
            account.stop_reason = Some("payment_failed".to_string());
            account.updated_at = now;
            Ok(())
        }
        "charge.refunded" => {
            account.refunded = true;
            account.status = "refunded".to_string();
            account.stopped_at = Some(now);
            account.stop_reason = Some("refunded".to_string());
            account.updated_at = now;
            Ok(())
        }
        _ => Ok(()),
    }
}

fn complete_checkout(
    account: &mut Account,
    data: &mut StoreData,
    object: &Value,
    period_end: Option<u64>,
    now: u64,
) -> Result<(), ApiError> {
    let plan_id = object
        .get("metadata")
        .and_then(|meta| meta.get("plan"))
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::bad_request("the checkout session has no plan"))?;
    let plan = plans::find_plan(plan_id)
        .ok_or_else(|| ApiError::bad_request("the checkout session names an unknown plan"))?;
    if let Some(session_id) = object.get("id").and_then(Value::as_str) {
        data.pending_founder_sessions.retain(|id| id != session_id);
    }
    if plan.id == "founder_lifetime" {
        return complete_founder_checkout(account, data, object, now);
    }
    if plan.id == "student_monthly" {
        account.student_verified_at = Some(now);
        account.student_verified_until = Some(now + 365 * 86_400);
    }
    if plan.id == "supporter_monthly" {
        let amount = object
            .get("amount_total")
            .and_then(Value::as_u64)
            .or_else(|| {
                object
                    .get("metadata")
                    .and_then(|meta| meta.get("amount_cents"))
                    .and_then(Value::as_str)
                    .and_then(|text| text.parse().ok())
            });
        account.supporter_amount_cents =
            Some(plans::supporter_amount(&plan, amount).map_err(ApiError::bad_request)?);
    }
    set_paid_subscription(account, object, plan.id, period_end, now);
    Ok(())
}

fn complete_founder_checkout(
    account: &mut Account,
    data: &mut StoreData,
    object: &Value,
    now: u64,
) -> Result<(), ApiError> {
    if !account.founder {
        if data.founders_sold >= plans::FOUNDER_CAP {
            return Err(ApiError::conflict(
                "founder_cap_reached",
                "The Founder lifetime relay deal is sold out (500 buyers).",
            ));
        }
        data.founders_sold += 1;
        account.founder = true;
        account.founder_guarantee_until = Some(now + plans::FOUNDER_GUARANTEE_YEARS * 365 * 86_400);
    }
    account.plan = Some("founder_lifetime".to_string());
    account.status = "active".to_string();
    account.current_period_end = None;
    account.stripe_customer_id = object
        .get("customer")
        .and_then(Value::as_str)
        .map(str::to_string);
    account.stripe_subscription_id = None;
    account.trial_ends_at = None;
    account.refunded = false;
    account.stopped_at = None;
    account.stop_reason = None;
    account.updated_at = now;
    Ok(())
}

fn set_paid_subscription(
    account: &mut Account,
    object: &Value,
    plan_id: &str,
    period_end: Option<u64>,
    now: u64,
) {
    account.plan = Some(plan_id.to_string());
    account.status = "active".to_string();
    account.current_period_end = period_end.or(Some(now + period_seconds(plan_id)));
    account.cancel_at_period_end = false;
    account.refunded = false;
    account.trial_started_at = None;
    account.trial_ends_at = None;
    account.stopped_at = None;
    account.stop_reason = None;
    account.stripe_customer_id = object
        .get("customer")
        .and_then(Value::as_str)
        .map(str::to_string);
    account.stripe_subscription_id = object
        .get("subscription")
        .and_then(Value::as_str)
        .map(str::to_string);
    account.updated_at = now;
}

fn period_seconds(plan_id: &str) -> u64 {
    match plan_id {
        "relay_annual" => 365 * 86_400,
        _ => 30 * 86_400,
    }
}

fn apply_subscription(
    account: &mut Account,
    status: &str,
    period_end: Option<u64>,
    object: &Value,
    now: u64,
) {
    account.status = status.to_string();
    if let Some(end) = period_end {
        account.current_period_end = Some(end);
    }
    if let Some(flag) = object.get("cancel_at_period_end").and_then(Value::as_bool) {
        account.cancel_at_period_end = flag;
    }
    if let Some(plan) = object
        .get("metadata")
        .and_then(|meta| meta.get("plan"))
        .and_then(Value::as_str)
    {
        account.plan = Some(plan.to_string());
    }
    if matches!(status, "canceled" | "past_due" | "unpaid" | "refunded") {
        account.stopped_at = Some(now);
        account.stop_reason = Some(
            if status == "past_due" || status == "unpaid" {
                "payment_failed"
            } else {
                "canceled"
            }
            .to_string(),
        );
    } else if status == "active" {
        account.stopped_at = None;
        account.stop_reason = None;
        account.refunded = false;
    }
    account.updated_at = now;
}

fn locate_account(data: &StoreData, object: &Value) -> Result<Option<String>, ApiError> {
    if let Some(id) = object
        .get("metadata")
        .and_then(|meta| meta.get("account_id"))
        .and_then(Value::as_str)
        .and_then(|id| {
            data.accounts
                .iter()
                .find(|a| a.id == id)
                .map(|a| a.id.clone())
        })
    {
        return Ok(Some(id));
    }
    if let Some(client_id) = object
        .get("client_reference_id")
        .and_then(Value::as_str)
        .and_then(|id| {
            data.accounts
                .iter()
                .find(|a| a.id == id)
                .map(|a| a.id.clone())
        })
    {
        return Ok(Some(client_id));
    }
    if let Some(sub) = object.get("subscription").and_then(Value::as_str)
        && let Some(account) = data
            .accounts
            .iter()
            .find(|a| a.stripe_subscription_id.as_deref() == Some(sub))
    {
        return Ok(Some(account.id.clone()));
    }
    if let Some(id) = object.get("id").and_then(Value::as_str)
        && let Some(account) = data
            .accounts
            .iter()
            .find(|a| a.stripe_subscription_id.as_deref() == Some(id))
    {
        return Ok(Some(account.id.clone()));
    }
    if let Some(customer) = object.get("customer").and_then(Value::as_str)
        && let Some(account) = data
            .accounts
            .iter()
            .find(|a| a.stripe_customer_id.as_deref() == Some(customer))
    {
        return Ok(Some(account.id.clone()));
    }
    Ok(None)
}
