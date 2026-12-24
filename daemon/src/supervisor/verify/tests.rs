use super::*;
use crate::json::parse;

fn temp_dir(name: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "hutch-verify-{name}-{}-{}",
        std::process::id(),
        crate::time::unix_millis()
    ));
    std::fs::create_dir_all(&path).expect("dir");
    path
}

#[test]
fn deterministic_checks_pass_and_fail_with_tails() {
    let dir = temp_dir("checks");
    std::fs::write(dir.join("report.md"), "done").expect("file");
    let plan = VerificationPlan::parse(
        &parse(
            r#"{"checks":[{"kind":"file_exists","path":"report.md"},{"kind":"command","argv":["sh","-c","exit 0"]}]}"#,
        )
        .expect("json"),
    )
    .expect("plan");
    let outcome = evaluate(&plan, &dir, &|| false);
    assert!(outcome.passed);
    assert_eq!(outcome.basis, "deterministic");
    assert_eq!(outcome.checks_passed, 2);
    let failing = VerificationPlan::parse(
        &parse(r#"{"checks":[{"kind":"command","argv":["sh","-c","echo boom >&2; exit 7"]}]}"#)
            .expect("json"),
    )
    .expect("plan");
    let outcome = evaluate(&failing, &dir, &|| false);
    assert!(!outcome.passed);
    assert_eq!(outcome.checks_failed, 1);
    let output = outcome.checks[0]
        .get("output_tail")
        .and_then(Json::as_str)
        .expect("tail");
    assert!(output.contains("boom"), "{output}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn empty_plan_is_honestly_unavailable_and_traversal_fails() {
    let dir = temp_dir("empty");
    let outcome = evaluate(&VerificationPlan::default(), &dir, &|| false);
    assert!(!outcome.passed);
    assert_eq!(outcome.basis, "unavailable");
    let plan = VerificationPlan::parse(
        &parse(r#"{"checks":[{"kind":"file_exists","path":"missing.md"}]}"#).expect("json"),
    )
    .expect("plan");
    let outcome = evaluate(&plan, &dir, &|| false);
    assert!(!outcome.passed);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn outside_workspace_commands_and_symlink_escapes_fail_closed() {
    let dir = temp_dir("confinement");
    let outside = temp_dir("outside");
    let secret = outside.join("secret.txt");
    std::fs::write(&secret, "outside").expect("outside file");
    let plan = VerificationPlan::parse(
        &parse(r#"{"checks":[{"kind":"command","argv":["cat","/etc/hosts"]}]}"#).expect("json"),
    )
    .expect("plan");
    let outcome = evaluate(&plan, &dir, &|| false);
    assert!(!outcome.passed);
    assert_eq!(outcome.basis, "deterministic");
    let output = outcome.checks[0]
        .get("output_tail")
        .and_then(Json::as_str)
        .expect("tail");
    assert!(
        output.contains("blocked by workspace confinement"),
        "{output}"
    );

    #[cfg(unix)]
    {
        let link = dir.join("escape.md");
        std::os::unix::fs::symlink(&secret, &link).expect("symlink");
        let plan = VerificationPlan::parse(
            &parse(r#"{"checks":[{"kind":"file_exists","path":"escape.md"}]}"#).expect("json"),
        )
        .expect("plan");
        let outcome = evaluate(&plan, &dir, &|| false);
        assert!(!outcome.passed);
        let output = outcome.checks[0]
            .get("output_tail")
            .and_then(Json::as_str)
            .expect("tail");
        assert!(
            output.contains("resolves outside the workspace"),
            "{output}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&outside);
}

#[test]
fn cancelled_command_with_background_child_returns_promptly() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    let dir = temp_dir("cancel-bg");
    let flag = Arc::new(AtomicBool::new(false));
    let setter = Arc::clone(&flag);
    let handle = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        setter.store(true, Ordering::SeqCst);
    });
    let plan = VerificationPlan::parse(
        &parse(r#"{"checks":[{"kind":"command","argv":["sh","-c","sleep 5 & wait"]}]}"#)
            .expect("json"),
    )
    .expect("plan");
    let started = Instant::now();
    let outcome = evaluate(&plan, &dir, &|| flag.load(Ordering::SeqCst));
    handle.join().expect("setter");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "cancellation waited for the background child: {:?}",
        started.elapsed()
    );
    assert!(!outcome.passed);
    let tail = outcome.checks[0]
        .get("output_tail")
        .and_then(Json::as_str)
        .expect("tail");
    assert!(tail.contains("command cancelled"), "{tail}");
    let _ = std::fs::remove_dir_all(&dir);
}
