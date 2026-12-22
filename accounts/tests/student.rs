mod support;

use serde_json::json;
use support::{FakeStripe, TestService, entitlement, send_webhook_at};

const WEBHOOK_SECRET: &str = "whsec_scripted";
const NOW: u64 = 1_800_000_000;
const YEAR: u64 = 365 * 86_400;

fn purchase_student(service: &TestService, account_id: &str, token: &str) {
    let (status, checkout) = service.client.json(
        "POST",
        &format!("/v1/accounts/{account_id}/checkout"),
        Some(token),
        Some(&json!({"plan": "student_monthly"}).to_string()),
    );
    assert_eq!(status, 200, "{checkout}");
    let event = json!({
        "id": "evt_student_1",
        "type": "checkout.session.completed",
        "data": {"object": {
            "id": checkout["session_id"],
            "customer": "cus_student",
            "subscription": "sub_student",
            "metadata": {"account_id": account_id, "plan": "student_monthly"},
            "current_period_end": NOW + 5 * YEAR
        }}
    });
    let (status, receipt) = send_webhook_at(&service.client, WEBHOOK_SECRET, &event, NOW);
    assert_eq!(status, 200, "{receipt}");
}

#[test]
fn student_relay_requires_annual_reverification_under_the_test_clock() {
    let dir = support::temp_dir("student-clock");
    let clock = dir.join("clock");
    std::fs::write(&clock, NOW.to_string()).expect("clock");
    let stripe = FakeStripe::start();
    let service = TestService::start_with_clock("student", Some(&stripe), Some(clock.clone()));
    let (account_id, token, _) = service.create_account("student@example.com");
    purchase_student(&service, &account_id, &token);

    let active = entitlement(&service.client, &account_id, &token);
    assert_eq!(active["active"], true, "{active}");
    assert_eq!(active["plan"], "student_monthly");
    assert_eq!(active["student_verified_until"], NOW + YEAR);

    std::fs::write(&clock, (NOW + YEAR).to_string()).expect("advance clock");
    let lapsed = entitlement(&service.client, &account_id, &token);
    assert_eq!(lapsed["active"], false, "{lapsed}");
    assert_eq!(lapsed["relay_enabled"], false);
    assert_eq!(lapsed["status"], "student_verification_required");
    assert_eq!(lapsed["stop_reason"], "student_verification_lapsed");
    assert_eq!(lapsed["stopped_at"], NOW + YEAR);
    let (status, sync) = service.client.json(
        "POST",
        &format!("/v1/sync/{account_id}"),
        Some(&token),
        Some(&json!({"ciphertext": "opaque"}).to_string()),
    );
    assert_eq!(status, 402, "{sync}");

    let (status, renewed) = service.client.json(
        "POST",
        &format!("/v1/accounts/{account_id}/student/reverify"),
        Some(&token),
        Some(&json!({}).to_string()),
    );
    assert_eq!(status, 200, "{renewed}");
    assert_eq!(renewed["entitlement"]["active"], true);
    assert_eq!(renewed["entitlement"]["relay_enabled"], true);
    assert_eq!(
        renewed["entitlement"]["student_verified_until"],
        NOW + 2 * YEAR
    );
}
