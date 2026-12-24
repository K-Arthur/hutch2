use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::json;

use super::probe::{
    CommandOutput, Runner, parse_bool_word, parse_dbus_bool, parse_env_override, probe_linux_with,
    probe_macos_with, probe_windows_with,
};
use super::{clear_cache, detect, normalize_choice};

struct FakeRunner {
    responses: Mutex<VecDeque<Result<CommandOutput, String>>>,
    calls: Mutex<Vec<String>>,
}

impl FakeRunner {
    fn new(responses: Vec<Result<CommandOutput, String>>) -> Self {
        Self {
            responses: Mutex::new(responses.into()),
            calls: Mutex::new(Vec::new()),
        }
    }
}

impl Runner for FakeRunner {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        _timeout: Duration,
    ) -> Result<CommandOutput, String> {
        self.calls
            .lock()
            .expect("calls")
            .push(format!("{program} {}", args.join(" ")));
        self.responses
            .lock()
            .expect("responses")
            .pop_front()
            .unwrap_or_else(|| Err(format!("{program}: not configured")))
    }
}

fn out(code: Option<i32>, stdout: &str) -> Result<CommandOutput, String> {
    Ok(CommandOutput {
        code,
        stdout: stdout.to_string(),
    })
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("hutch-screen-reader-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[test]
fn dbus_and_bool_outputs_parse_from_fixtures() {
    assert_eq!(parse_dbus_bool("(true,)\n"), Some(true));
    assert_eq!(parse_dbus_bool("(<true>,)"), Some(true));
    assert_eq!(parse_dbus_bool("b true"), Some(true));
    assert_eq!(parse_dbus_bool("(false,)"), Some(false));
    assert_eq!(parse_dbus_bool("b false"), Some(false));
    assert_eq!(parse_dbus_bool("garbage"), None);
    assert_eq!(parse_bool_word("true\n"), Some(true));
    assert_eq!(parse_bool_word("False\n"), Some(false));
    assert_eq!(parse_bool_word("'true'"), Some(true));
    assert_eq!(parse_bool_word("maybe"), None);
}

#[test]
fn linux_prefers_dbus_and_falls_back_to_gsettings_then_off() {
    let runner = FakeRunner::new(vec![out(Some(0), "(true,)\n")]);
    let result = probe_linux_with(&runner);
    assert!(result.available && result.enabled);
    assert_eq!(result.source, "linux-dbus");

    let runner = FakeRunner::new(vec![out(Some(1), ""), out(Some(0), "b true\n")]);
    let result = probe_linux_with(&runner);
    assert!(result.enabled);
    assert_eq!(result.source, "linux-dbus");

    let runner = FakeRunner::new(vec![
        out(Some(1), ""),
        out(Some(1), ""),
        out(Some(1), ""),
        out(Some(0), "false\n"),
    ]);
    let result = probe_linux_with(&runner);
    assert!(result.available && !result.enabled);
    assert_eq!(result.source, "linux-gsettings");

    let runner = FakeRunner::new(vec![
        out(Some(1), ""),
        out(Some(1), ""),
        out(Some(1), ""),
        Err("gsettings missing".to_string()),
        out(Some(0), "true\n"),
    ]);
    let result = probe_linux_with(&runner);
    assert!(result.available && result.enabled);
    assert_eq!(result.source, "linux-gsettings");

    let runner = FakeRunner::new(vec![
        Err("gdbus missing".to_string()),
        Err("busctl missing".to_string()),
        Err("gdbus missing".to_string()),
        Err("gsettings missing".to_string()),
        Err("gsettings missing".to_string()),
    ]);
    let result = probe_linux_with(&runner);
    assert!(!result.available && !result.enabled);
    assert_eq!(result.source, "none");
    assert!(result.error.is_some());
}

#[test]
fn linux_ignores_a_toolkit_flag_when_screen_reader_enabled_is_false() {
    let runner = FakeRunner::new(vec![
        out(Some(1), ""),
        out(Some(1), ""),
        out(Some(1), ""),
        out(Some(0), "false\n"),
        out(Some(0), "true\n"),
    ]);
    let result = probe_linux_with(&runner);
    assert!(result.available && !result.enabled);
    let calls = runner.calls.lock().expect("calls").clone();
    assert_eq!(
        calls.len(),
        4,
        "toolkit-accessibility must not be consulted: {calls:?}"
    );
}

#[test]
fn macos_voiceover_probe_uses_pgrep_exit_codes() {
    let runner = FakeRunner::new(vec![out(Some(0), "1234\n")]);
    let result = probe_macos_with(&runner);
    assert!(result.available && result.enabled);
    assert_eq!(result.source, "macos-process");

    let runner = FakeRunner::new(vec![out(Some(1), "")]);
    let result = probe_macos_with(&runner);
    assert!(result.available && !result.enabled);

    let runner = FakeRunner::new(vec![
        Err("pgrep missing".to_string()),
        Err("pgrep missing".to_string()),
    ]);
    let result = probe_macos_with(&runner);
    assert!(!result.available && !result.enabled);
    assert_eq!(result.source, "none");
}

#[test]
fn windows_uses_spi_powershell_then_narrator_tasklist() {
    let runner = FakeRunner::new(vec![out(Some(0), "True\n")]);
    let result = probe_windows_with(&runner);
    assert!(result.available && result.enabled);
    assert_eq!(result.source, "windows-spi");

    let runner = FakeRunner::new(vec![out(Some(0), "False\n")]);
    let result = probe_windows_with(&runner);
    assert!(result.available && !result.enabled);

    let runner = FakeRunner::new(vec![
        Err("powershell missing".to_string()),
        out(Some(0), "Narrator.exe 1234 Console 1 20,000 K\n"),
    ]);
    let result = probe_windows_with(&runner);
    assert!(result.available && result.enabled);

    let runner = FakeRunner::new(vec![
        Err("powershell missing".to_string()),
        out(
            Some(0),
            "INFO: No tasks are running which match the specified criteria.\n",
        ),
    ]);
    let result = probe_windows_with(&runner);
    assert!(result.available && !result.enabled);

    let runner = FakeRunner::new(vec![
        Err("powershell missing".to_string()),
        Err("tasklist missing".to_string()),
    ]);
    let result = probe_windows_with(&runner);
    assert!(!result.available && !result.enabled);
}

#[test]
fn env_override_and_choice_normalization_are_strict() {
    assert_eq!(parse_env_override(Some("1")), Some(true));
    assert_eq!(parse_env_override(Some("0")), Some(false));
    assert_eq!(parse_env_override(Some(" TRUE ")), Some(true));
    assert_eq!(parse_env_override(Some("off")), Some(false));
    assert_eq!(parse_env_override(Some("maybe")), None);
    assert_eq!(parse_env_override(None), None);
    assert_eq!(normalize_choice(Some("on")), "on");
    assert_eq!(normalize_choice(Some("off")), "off");
    assert_eq!(normalize_choice(Some("auto")), "auto");
    assert_eq!(normalize_choice(Some("loud")), "auto");
    assert_eq!(normalize_choice(None), "auto");
}

#[test]
fn explicit_on_and_off_never_run_a_probe_or_cache() {
    clear_cache();
    let dir = temp_dir("explicit");
    let on = detect(&dir, Some("on")).expect("on");
    assert_eq!(on.choice, "on");
    assert!(on.available && on.enabled);
    assert!(on.checked_at.ends_with('Z'));
    let off = detect(&dir, Some("off")).expect("off");
    assert_eq!(off.choice, "off");
    assert!(off.available && !off.enabled);
    let json = off.to_json();
    for field in [
        "choice",
        "available",
        "enabled",
        "source",
        "checked_at",
        "error",
    ] {
        assert!(json.get(field).is_some(), "missing {field}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn detect_reads_stored_preference_when_choice_is_omitted() {
    clear_cache();
    let dir = temp_dir("stored");
    let prefs_dir = dir.join("desktop");
    std::fs::create_dir_all(&prefs_dir).expect("prefs dir");
    std::fs::write(
        prefs_dir.join("preferences.json"),
        json!({ "appearance": { "screen_reader": "off" } }).to_string(),
    )
    .expect("prefs");
    let detection = detect(&dir, None).expect("detect from prefs");
    assert_eq!(detection.choice, "off");
    assert!(!detection.enabled);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn timed_out_probe_kills_and_reaps_the_child() {
    let started = std::time::Instant::now();
    let result =
        super::probe::SystemRunner.run("sh", &["-c", "sleep 5"], Duration::from_millis(100));
    assert!(result.is_err());
    assert!(result.expect_err("timeout").contains("timed out"));
    assert!(started.elapsed() < Duration::from_secs(2));
}
