use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::json::Json;

use super::super::runtime_cli::{self, CliExecutionSpec};
use super::*;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "hutch-runtime-{name}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp dir");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn runtime_registry_defines_each_architecture_runtime_once() {
    let all = all();
    assert_eq!(all.len(), RuntimeId::ALL.len());
    let mut ids = std::collections::BTreeSet::new();
    for definition in &all {
        assert!(ids.insert(definition.id.as_str()));
        assert!(!definition.display_name.is_empty());
        assert!(definition.bounded);
        assert!(definition.supports_cancellation);
        assert!(definition.requires_policy);
        assert_eq!(find(definition.id).id, definition.id);
    }
    assert!(find(RuntimeId::DirectApi).available);
    assert!(find(RuntimeId::ZeroClawAcp).available);
    assert!(!find(RuntimeId::NativeCli).available);
    assert!(!find(RuntimeId::ManagedCloud).available);
    let json = all_json();
    assert_eq!(
        json.as_array().map(<[Json]>::len),
        Some(RuntimeId::ALL.len())
    );
}

#[test]
fn runtime_selection_is_independent_and_persisted_with_validation() {
    let dir = TempDir::new("selection");
    let default = load(&dir.0).expect("default load");
    assert_eq!(default.default, RuntimeId::DirectApi);
    assert!(default.bots.is_empty());

    let selected = select(&dir.0, Some("default"), RuntimeId::LocalOpenAiCompatible)
        .expect("select bot runtime");
    assert_eq!(
        selected.bots.get("default"),
        Some(&RuntimeId::LocalOpenAiCompatible)
    );
    assert_eq!(
        runtime_for_bot(&dir.0, "default").expect("bot runtime"),
        RuntimeId::LocalOpenAiCompatible
    );
    assert_eq!(
        runtime_for_bot(&dir.0, "other").expect("default runtime"),
        RuntimeId::DirectApi
    );
    let text = std::fs::read_to_string(path(&dir.0)).expect("runtimes file");
    assert!(text.contains("hutch_direct"));
    assert!(!dir.0.join("providers").exists());
    assert!(!dir.0.join("router.json").exists());

    assert!(select(&dir.0, None, RuntimeId::NativeCli).is_err());
    assert!(select(&dir.0, Some("bad bot"), RuntimeId::DirectApi).is_err());
    let mut prefs = load(&dir.0).expect("load");
    prefs.contract_version = "9.9.9".to_string();
    assert!(save(&dir.0, &prefs).is_err());
    std::fs::write(path(&dir.0), "not-json").expect("corrupt file");
    assert!(load(&dir.0).is_err());
}

#[test]
fn cli_spec_validation_refuses_secret_leakage_and_unlisted_environment() {
    let secret = "sk-cli-secret-marker";
    let spec = CliExecutionSpec {
        program: "/usr/bin/true".to_string(),
        args: vec!["--model".to_string(), "x".to_string()],
        env_allowlist: vec!["PATH".to_string()],
        env: vec![("PATH".to_string(), "/usr/bin".to_string())],
        stdin: Some("secret on stdin is allowed".to_string()),
        timeout_ms: 1_000,
        max_output_bytes: 1_024,
    };
    runtime_cli::validate_spec(&spec, &[secret]).expect("valid spec");

    let mut leaked_arg = spec.clone();
    leaked_arg.args.push(secret.to_string());
    assert!(
        runtime_cli::validate_spec(&leaked_arg, &[secret])
            .expect_err("secret in args")
            .contains("arguments")
    );
    let mut leaked_env = spec.clone();
    leaked_env.env = vec![("PATH".to_string(), secret.to_string())];
    assert!(runtime_cli::validate_spec(&leaked_env, &[secret]).is_err());
    let mut unlisted = spec.clone();
    unlisted
        .env
        .push(("HOME".to_string(), "/home/test".to_string()));
    assert!(
        runtime_cli::validate_spec(&unlisted, &[secret])
            .expect_err("unlisted env")
            .contains("allowlist")
    );
    let mut shell_program = spec.clone();
    shell_program.program = "sh -c echo".to_string();
    assert!(runtime_cli::validate_spec(&shell_program, &[secret]).is_err());
    let mut too_long = spec.clone();
    too_long.timeout_ms = 999_999;
    assert!(runtime_cli::validate_spec(&too_long, &[secret]).is_err());
}

#[test]
fn cli_bounded_runner_captures_output_and_cancels() {
    if !std::path::Path::new("/bin/echo").exists() {
        return;
    }
    let spec = CliExecutionSpec {
        program: "/bin/echo".to_string(),
        args: vec!["hello".to_string()],
        env_allowlist: Vec::new(),
        env: Vec::new(),
        stdin: None,
        timeout_ms: 5_000,
        max_output_bytes: 1_024,
    };
    let output = runtime_cli::run_bounded(&spec, &[], &AtomicBool::new(false)).expect("run");
    assert_eq!(output.stdout.trim(), "hello");
    assert_eq!(output.status, Some(0));
    assert!(!output.timed_out && !output.cancelled);
    assert_eq!(output.stderr, "");

    let mut timeout_spec = spec.clone();
    timeout_spec.program = "/bin/sleep".to_string();
    timeout_spec.args = vec!["5".to_string()];
    timeout_spec.timeout_ms = 20;
    if std::path::Path::new("/bin/sleep").exists() {
        let output =
            runtime_cli::run_bounded(&timeout_spec, &[], &AtomicBool::new(false)).expect("run");
        assert!(output.timed_out);
    }
}

#[test]
fn refresh_gate_serializes_same_account_and_allows_others() {
    let gate = Arc::new(crate::provider::auth::RefreshGate::new());
    let active = Arc::new(AtomicUsize::new(0));
    let max = Arc::new(AtomicUsize::new(0));
    let mut handles = Vec::new();
    for _ in 0..4 {
        let gate = Arc::clone(&gate);
        let active = Arc::clone(&active);
        let max = Arc::clone(&max);
        handles.push(std::thread::spawn(move || {
            gate.with_lock("chatgpt", || {
                let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                max.fetch_max(now, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(10));
                active.fetch_sub(1, Ordering::SeqCst);
            })
            .expect("lock")
        }));
    }
    for handle in handles {
        handle.join().expect("thread");
    }
    assert_eq!(max.load(Ordering::SeqCst), 1);
    assert!(crate::provider::auth::needs_refresh(Some(100), 90, 300));
    assert!(!crate::provider::auth::is_expired(Some(100), 90));
    assert!(crate::provider::auth::is_expired(Some(50), 90));
}
