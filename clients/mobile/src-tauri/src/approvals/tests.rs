use super::*;

fn approval(state: &str, options: &[&str]) -> Value {
    json!({
        "id": "hutch-approval-1",
        "run_id": "run-1",
        "state": state,
        "action": {"class": "send", "tool": "send_email"},
        "target": {"kind": "recipient", "value": "dana@example.test"},
        "summary": "Send the venue reply to Dana",
        "options": options.iter().map(|d| json!({"decision": d, "label": d})).collect::<Vec<_>>(),
    })
}

#[test]
fn confirmation_policy_always_prompts_sends_and_payments() {
    assert!(needs_confirmation("every", "write"));
    assert!(needs_confirmation("sending_payments", "send"));
    assert!(needs_confirmation("sending_payments", "pay"));
    assert!(!needs_confirmation("sending_payments", "write"));
    assert!(needs_confirmation("unknown-mode", "write"));
}

#[test]
fn refusal_codes_split_expiry_and_offered_options() {
    assert_eq!(
        check_pending_and_offered(&approval("pending", &["approve_once", "deny"]), "deny"),
        Ok(())
    );
    let expired =
        check_pending_and_offered(&approval("expired", &["deny"]), "deny").expect_err("expired");
    assert!(expired.starts_with("approval_expired:"));
    let decided =
        check_pending_and_offered(&approval("approved", &["deny"]), "deny").expect_err("decided");
    assert!(decided.starts_with("approval_already_decided:"));
    let off = check_pending_and_offered(
        &approval("pending", &["approve_once", "deny"]),
        "approve_class",
    )
    .expect_err("not offered");
    assert!(off.starts_with("option_not_offered:"));
}

#[test]
fn private_runs_are_recognised_before_signing() {
    assert!(private_id("private-approval-1"));
    assert!(is_private_approval(
        &json!({"id": "private-approval-1", "run_id": "private-1"})
    ));
    assert!(is_private_approval(
        &json!({"id": "x", "run_id": "private-run-1"})
    ));
    assert!(!is_private_approval(&approval("pending", &["deny"])));
}

#[test]
fn confirmation_copy_is_clean_and_bounded() {
    let mut item = approval("pending", &["deny"]);
    item["summary"] = json!("  Send\t the reply\n to Dana  ");
    assert_eq!(
        confirmation_description(&item),
        "Send the reply to Dana. Use your fingerprint, face or phone PIN."
    );
    item["summary"] = json!("word ".repeat(80));
    let text = confirmation_description(&item);
    assert!(text.len() < 220);
    assert!(text.ends_with(". Use your fingerprint, face or phone PIN."));
}

#[test]
fn rfc3339_expiry_formats_utc_dates() {
    assert_eq!(format_rfc3339(0), "1970-01-01T00:00:00Z");
    assert_eq!(format_rfc3339(951_782_400), "2000-02-29T00:00:00Z");
    assert!(standing_expires_at().ends_with('Z'));
}
