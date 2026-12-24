use super::*;
use crate::json::parse;

#[test]
fn parses_valid_verification_plans_and_defaults() {
    let plan = VerificationPlan::parse(&parse(r#"{}"#).expect("json")).expect("default");
    assert!(plan.checks.is_empty());
    assert_eq!(plan.max_steps, DEFAULT_MAX_STEPS);
    let plan = VerificationPlan::parse(
        &parse(
            r#"{"checks":[{"kind":"command","argv":["cargo","test"],"timeout_ms":120000},{"kind":"file_exists","path":"report.md"}],"max_steps":3}"#,
        )
        .expect("json"),
    )
    .expect("plan");
    assert_eq!(plan.checks.len(), 2);
    assert_eq!(plan.max_steps, 3);
    assert_eq!(
        plan.to_json().get("max_steps").and_then(Json::as_u64),
        Some(3)
    );
}

#[test]
fn rejects_invalid_verification_plans() {
    for text in [
        r#"{"max_steps":0}"#,
        r#"{"max_steps":21}"#,
        r#"{"checks":[{"kind":"command","argv":[]}]}"#,
        r#"{"checks":[{"kind":"command","argv":["sh"]},{"kind":"other"}]}"#,
        r#"{"checks":[{"kind":"file_exists","path":"../outside"}]}"#,
        r#"{"checks":[{"kind":"file_exists","path":"/etc/passwd"}]}"#,
        r#"{"checks":[{}],"unknown":true}"#,
    ] {
        assert!(
            VerificationPlan::parse(&parse(text).expect("json")).is_err(),
            "{text}"
        );
    }
}

#[test]
fn registry_tracks_persistent_runs_and_cancellation() {
    let registry = PersistentRegistry::new();
    assert!(!registry.is_persistent("run-1"));
    registry.register("run-1", None);
    assert!(registry.is_persistent("run-1"));
    assert!(!registry.is_cancelled("run-1"));
    registry.cancel("run-1");
    assert!(registry.is_cancelled("run-1"));
    registry.finish("run-1");
    assert!(!registry.is_persistent("run-1"));
    assert!(!registry.is_cancelled("run-1"));
    assert!(registry.plan("run-1").is_none());
}
