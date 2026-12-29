use super::support::{format_rfc3339, standing_expires_at};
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

#[test]
fn approval_cache_roundtrips_public_records_and_refuses_private() {
    let dir = std::env::temp_dir().join(format!(
        "hutch-approval-cache-{}-{}",
        std::process::id(),
        CacheCounter::next()
    ));
    let item = approval("pending", &["approve_once", "deny"]);
    cache::save(&dir, &item).expect("save");
    assert_eq!(
        cache::load(&dir, "hutch-approval-1").expect("load"),
        Some(item.clone())
    );
    assert!(
        cache::load(&dir, "hutch-approval-2")
            .expect("missing")
            .is_none()
    );
    let private = json!({"id": "private-approval-1", "run_id": "private-1"});
    assert!(cache::save(&dir, &private).is_err());
    let path = cache::approval_path(&dir, "hutch-approval-1");
    std::fs::write(&path, "not json").expect("corrupt");
    assert!(cache::load(&dir, "hutch-approval-1").is_err());
    cache::clear(&dir).expect("clear");
    cache::clear(&dir).expect("clear again");
    let _ = std::fs::remove_dir_all(dir);
}

struct CacheCounter;

impl CacheCounter {
    fn next() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static VALUE: AtomicU64 = AtomicU64::new(1);
        VALUE.fetch_add(1, Ordering::SeqCst)
    }
}

#[test]
fn the_phone_never_sends_allow_run_and_encodes_a_picture() {
    assert!(validate_decision("approve_once").is_ok());
    assert!(validate_decision("deny").is_ok());
    assert!(validate_decision("allow_run").is_err());
    assert_eq!(base64_encode(b"f"), "Zg==");
    assert_eq!(base64_encode(b"foo"), "Zm9v");
    assert_eq!(base64_encode(&[251, 255, 254]), "+//+");
}
