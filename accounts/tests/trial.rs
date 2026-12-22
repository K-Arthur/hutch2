mod support;

use serde_json::json;
use support::{FakeStripe, TestService, entitlement};

#[test]
fn trial_stops_at_day_30_with_no_charge_attempt_and_no_card() {
    let dir = support::temp_dir("clock");
    let clock = dir.join("clock");
    std::fs::write(&clock, "1767225600").expect("clock");
    let stripe = FakeStripe::start();
    let service = TestService::start_with_clock("trial", Some(&stripe), Some(clock.clone()));
    let (account_id, token, _) = service.create_account("trial@example.com");
    let (status, started) = service.client.json(
        "POST",
        &format!("/v1/accounts/{account_id}/trial"),
        Some(&token),
        Some(&json!({}).to_string()),
    );
    assert_eq!(status, 200, "{started}");
    let day_zero = entitlement(&service.client, &account_id, &token);
    assert_eq!(day_zero["active"], true);
    assert_eq!(day_zero["relay_enabled"], true);
    assert_eq!(day_zero["sync_enabled"], true);
    assert_eq!(day_zero["status"], "trialing");
    assert_eq!(day_zero["trial_ends_at"], 1767225600u64 + 30 * 86_400);
    assert!(
        stripe.requests.lock().unwrap().is_empty(),
        "the trial called Stripe"
    );
    let stored = std::fs::read_to_string(&service.data_file).expect("store");
    let data: serde_json::Value = serde_json::from_str(&stored).expect("store json");
    let account = &data["accounts"][0];
    assert!(account["stripe_customer_id"].is_null());
    assert!(account["stripe_subscription_id"].is_null());
    assert!(account["plan"].is_null());

    std::fs::write(&clock, (1767225600u64 + 30 * 86_400).to_string()).expect("advance");
    let day_thirty = entitlement(&service.client, &account_id, &token);
    assert_eq!(day_thirty["active"], false);
    assert_eq!(day_thirty["relay_enabled"], false);
    assert_eq!(day_thirty["status"], "trial_ended");
    assert_eq!(day_thirty["stop_reason"], "trial_ended");
    assert_eq!(day_thirty["stopped_at"], 1767225600u64 + 30 * 86_400);
    assert!(
        stripe.requests.lock().unwrap().is_empty(),
        "day 30 attempted a charge"
    );
}
