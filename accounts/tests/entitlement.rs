mod support;

use serde_json::json;
use support::{FakeStripe, TestService, check_page, entitlement, send_webhook};

const WEBHOOK_SECRET: &str = "whsec_scripted";

#[test]
fn checkout_page_shows_lapse_sentence_and_both_prices_on_one_screen() {
    let service = TestService::start("checkout-page", None);
    let html = check_page(&service.client);
    assert!(html.contains("When your subscription lapses, the relay stops."));
    assert!(html.contains("Every local feature, transcript and memory stays fully usable."));
    assert!(html.contains("$9 a month"));
    assert!(html.contains("$90 a year"));
    assert!(html.contains("never gated"));
    assert!(html.contains("30-day trial with no card"));
    assert!(html.contains("$4.99 a month"));
    assert!(html.contains("$149 once"));
    assert!(html.contains("500 buyers"));
    assert!(html.contains("minimum 3-year guarantee"));
    assert!(html.contains("$3 to $5 a month"));
    assert!(html.contains("give a month, get a month"));
    assert!(html.contains("up to 6 earned months a year"));
}

#[test]
fn purchase_and_refund_are_driven_by_signed_idempotent_webhooks() {
    let stripe = FakeStripe::start();
    let service = TestService::start("purchase", Some(&stripe));
    let (account_id, token, _) = service.create_account("buyer@example.com");
    let (status, checkout) = service.client.json(
        "POST",
        &format!("/v1/accounts/{account_id}/checkout"),
        Some(&token),
        Some(&json!({"plan": "relay_monthly"}).to_string()),
    );
    assert_eq!(status, 200, "{checkout}");
    assert_eq!(checkout["plan"], "relay_monthly");
    assert!(
        checkout["checkout_url"]
            .as_str()
            .unwrap()
            .contains("stripe-checkout")
    );
    assert_checkout_request(&stripe);
    let event = purchase_event(&account_id);
    assert_bad_signature_refused(&service, &event);
    let (status, receipt) = send_webhook(&service.client, WEBHOOK_SECRET, &event);
    assert_eq!(status, 200, "{receipt}");
    assert_eq!(receipt["duplicate"], false);
    let active = entitlement(&service.client, &account_id, &token);
    assert_eq!(active["active"], true);
    assert_eq!(active["relay_enabled"], true);
    assert_eq!(active["sync_enabled"], true);
    assert_eq!(active["plan"], "relay_monthly");
    let (status, duplicate) = send_webhook(&service.client, WEBHOOK_SECRET, &event);
    assert_eq!(status, 200);
    assert_eq!(duplicate["duplicate"], true);
    assert_refund_stops_relay(&service, &account_id, &token);
}

fn assert_checkout_request(stripe: &FakeStripe) {
    let stripe_requests = stripe.requests.lock().unwrap();
    assert!(
        stripe_requests
            .iter()
            .any(|request| request.path == "/v1/checkout/sessions")
    );
    let body = String::from_utf8_lossy(&stripe_requests[0].body);
    assert!(body.contains("unit_amount%5D=900") || body.contains("unit_amount=900"));
    assert!(body.contains("plan%5D=relay_monthly"));
}

fn purchase_event(account_id: &str) -> serde_json::Value {
    json!({
        "id": "evt_checkout_1",
        "type": "checkout.session.completed",
        "data": {"object": {
            "id": "cs_test_123",
            "customer": "cus_test_1",
            "subscription": "sub_test_1",
            "metadata": {"account_id": account_id, "plan": "relay_monthly"},
            "current_period_end": 1_893_456_000u64
        }}
    })
}

fn assert_bad_signature_refused(service: &TestService, event: &serde_json::Value) {
    let (account_id, token, _) = service.create_account("bad-sig@example.com");
    let mut forged = event.clone();
    forged["data"]["object"]["metadata"]["account_id"] = json!(account_id);
    let payload = forged.to_string();
    let (bad_status, _) = service.client.call(
        "POST",
        "/v1/stripe/webhook",
        &[("Stripe-Signature", "t=1767225600,v1=deadbeef")],
        &payload,
    );
    assert_eq!(bad_status, 400);
    assert_eq!(
        entitlement(&service.client, &account_id, &token)["active"],
        false
    );
}

fn assert_refund_stops_relay(service: &TestService, account_id: &str, token: &str) {
    let refund = json!({
        "id": "evt_refund_1",
        "type": "charge.refunded",
        "data": {"object": {
            "id": "ch_test_1",
            "customer": "cus_test_1",
            "refunded": true,
            "metadata": {"account_id": account_id}
        }}
    });
    let (status, receipt) = send_webhook(&service.client, WEBHOOK_SECRET, &refund);
    assert_eq!(status, 200, "{receipt}");
    let stopped = entitlement(&service.client, account_id, token);
    assert_eq!(stopped["active"], false);
    assert_eq!(stopped["relay_enabled"], false);
    assert_eq!(stopped["stop_reason"], "refunded");
    let (status, sync) = service.client.json(
        "POST",
        &format!("/v1/sync/{account_id}"),
        Some(token),
        Some(&json!({"ciphertext": "opaque"}).to_string()),
    );
    assert_eq!(status, 402, "{sync}");
    assert_eq!(sync["error"]["code"], "subscription_inactive");
}

#[test]
fn subscription_updates_and_failed_payment_transition_entitlement() {
    let stripe = FakeStripe::start();
    let service = TestService::start("transitions", Some(&stripe));
    let (account_id, token, _) = service.create_account("changes@example.com");
    let (status, _) = service.client.json(
        "POST",
        &format!("/v1/accounts/{account_id}/checkout"),
        Some(&token),
        Some(&json!({"plan": "relay_annual"}).to_string()),
    );
    assert_eq!(status, 200);
    let complete = json!({
        "id": "evt_c1", "type": "checkout.session.completed",
        "data": {"object": {"customer": "cus_2", "subscription": "sub_2",
            "metadata": {"account_id": account_id, "plan": "relay_annual"},
            "current_period_end": 1_893_456_000u64}}
    });
    assert_eq!(
        send_webhook(&service.client, WEBHOOK_SECRET, &complete).0,
        200
    );
    let updated = json!({
        "id": "evt_u1", "type": "customer.subscription.updated",
        "data": {"object": {"id": "sub_2", "customer": "cus_2", "status": "past_due",
            "current_period_end": 1_893_456_000u64,
            "metadata": {"account_id": account_id, "plan": "relay_annual"}}}
    });
    assert_eq!(
        send_webhook(&service.client, WEBHOOK_SECRET, &updated).0,
        200
    );
    let past_due = entitlement(&service.client, &account_id, &token);
    assert_eq!(past_due["active"], false);
    assert_eq!(past_due["stop_reason"], "payment_failed");
}

#[test]
fn household_device_limits_refuse_plainly() {
    let service = TestService::start("limits", None);
    let (account_id, token, _) = service.create_account("house@example.com");
    for index in 0..3 {
        add_device(
            &service,
            &account_id,
            &token,
            "desktop",
            &format!("desk-{index}"),
        );
    }
    let (status, refused) = add_device_raw(&service, &account_id, &token, "desktop", "desk-4");
    assert_eq!(status, 409);
    assert_eq!(refused["error"]["code"], "household_limit_reached");
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains("3 computers")
    );
    for index in 0..5 {
        add_device(
            &service,
            &account_id,
            &token,
            "phone",
            &format!("phone-{index}"),
        );
    }
    let (status, refused) = add_device_raw(&service, &account_id, &token, "phone", "phone-6");
    assert_eq!(status, 409);
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains("5 phones")
    );
    let (status, again) = add_device_raw(&service, &account_id, &token, "phone", "phone-0");
    assert_eq!(status, 200, "{again}");
    assert_eq!(again["household"]["phones_used"], 5);
}

fn add_device_raw(
    service: &TestService,
    account_id: &str,
    token: &str,
    kind: &str,
    device_id: &str,
) -> (u16, serde_json::Value) {
    service.client.json(
        "POST",
        &format!("/v1/accounts/{account_id}/devices"),
        Some(token),
        Some(&json!({"kind": kind, "device_id": device_id, "name": "Device"}).to_string()),
    )
}

fn add_device(service: &TestService, account_id: &str, token: &str, kind: &str, device_id: &str) {
    let (status, value) = add_device_raw(service, account_id, token, kind, device_id);
    assert_eq!(status, 200, "{value}");
}

#[test]
fn referral_gives_a_month_and_caps_at_six_per_year() {
    let service = TestService::start("referrals", None);
    let (referrer, referrer_token, code) = service.create_account("referrer@example.com");
    for index in 0..7 {
        let (account_id, token, _) = service.create_account(&format!("friend{index}@example.com"));
        let (status, value) = service.client.json(
            "POST",
            &format!("/v1/accounts/{account_id}/referrals/redeem"),
            Some(&token),
            Some(&json!({"code": code}).to_string()),
        );
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["referred_earned_month"], true);
        assert_eq!(value["referrer_earned_month"], index < 6);
    }
    let (status, view) = service.client.json(
        "GET",
        &format!("/v1/accounts/{referrer}/referral"),
        Some(&referrer_token),
        None,
    );
    assert_eq!(status, 200, "{view}");
    assert_eq!(view["earned_months_this_year"], 6);
    assert_eq!(view["max_months_per_year"], 6);
}

#[test]
fn founder_cap_and_live_stripe_key_are_refused() {
    let service = TestService::start("founder-cap", None);
    let (account_id, token, _) = service.create_account("founder@example.com");
    let (status, refused) = service.client.json(
        "POST",
        &format!("/v1/accounts/{account_id}/checkout"),
        Some(&token),
        Some(&json!({"plan": "founder_lifetime"}).to_string()),
    );
    assert_eq!(status, 503, "Stripe is not configured: {refused}");
    assert!(
        hutch_accounts::stripe::StripeConfig::new(
            "https://api.stripe.com".to_string(),
            "sk_live_forbidden".to_string(),
            "whsec_x".to_string()
        )
        .is_err()
    );
    assert!(!hutch_accounts::plans::founder_slot_available(500, 0));
    assert!(hutch_accounts::plans::founder_slot_available(499, 0));
    assert!(!hutch_accounts::plans::founder_slot_available(499, 1));
}

#[test]
fn sync_blob_is_opaque_and_only_served_while_active() {
    let stripe = FakeStripe::start();
    let service = TestService::start("sync", Some(&stripe));
    let (account_id, token, _) = service.create_account("sync@example.com");
    let (status, _) = service.client.json(
        "POST",
        &format!("/v1/accounts/{account_id}/checkout"),
        Some(&token),
        Some(&json!({"plan": "relay_monthly"}).to_string()),
    );
    assert_eq!(status, 200);
    let complete = json!({
        "id": "evt_sync_1", "type": "checkout.session.completed",
        "data": {"object": {"customer": "cus_sync", "subscription": "sub_sync",
            "metadata": {"account_id": account_id, "plan": "relay_monthly"},
            "current_period_end": 1_893_456_000u64}}
    });
    assert_eq!(
        send_webhook(&service.client, WEBHOOK_SECRET, &complete).0,
        200
    );
    let (status, stored) = service.client.json(
        "POST",
        &format!("/v1/sync/{account_id}"),
        Some(&token),
        Some(&json!({"ciphertext": "opaque-ciphertext-marker"}).to_string()),
    );
    assert_eq!(status, 200, "{stored}");
    let (status, fetched) =
        service
            .client
            .json("GET", &format!("/v1/sync/{account_id}"), Some(&token), None);
    assert_eq!(status, 200, "{fetched}");
    assert_eq!(fetched["ciphertext"], "opaque-ciphertext-marker");
}
