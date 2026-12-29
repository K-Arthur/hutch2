//! Platform probes and parsers for `screen_reader::detect`. Every command has
//! a deadline, kills and reaps its child on timeout, and every parse failure
//! falls through to the next signal or to the safe Off result.

use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(any(target_os = "linux", target_os = "macos", test))]
const DBUS_TIMEOUT: Duration = Duration::from_millis(250);
#[cfg(any(target_os = "windows", test))]
const WINDOWS_TIMEOUT: Duration = Duration::from_millis(750);
#[cfg(any(target_os = "windows", test))]
const TASKLIST_TIMEOUT: Duration = Duration::from_millis(500);

pub(super) struct ProbeResult {
    pub available: bool,
    pub enabled: bool,
    pub source: &'static str,
    pub error: Option<String>,
}

#[derive(Debug)]
pub(super) struct CommandOutput {
    pub code: Option<i32>,
    pub stdout: String,
}

pub(super) trait Runner {
    fn run(&self, program: &str, args: &[&str], timeout: Duration)
    -> Result<CommandOutput, String>;
}

pub(super) struct SystemRunner;

impl Runner for SystemRunner {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        timeout: Duration,
    ) -> Result<CommandOutput, String> {
        run_bounded(program, args, timeout)
    }
}

fn run_bounded(program: &str, args: &[&str], timeout: Duration) -> Result<CommandOutput, String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("{program}: {error}"))?;
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} timed out"));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program}: {error}"));
            }
        }
    };
    let stdout = read_pipe(child.stdout.take());
    let _ = read_pipe(child.stderr.take());
    Ok(CommandOutput {
        code: status.code(),
        stdout,
    })
}

fn read_pipe<R: Read>(pipe: Option<R>) -> String {
    let mut text = String::new();
    if let Some(mut handle) = pipe {
        let _ = handle.read_to_string(&mut text);
    }
    text
}

pub(super) fn parse_env_override(raw: Option<&str>) -> Option<bool> {
    match raw?.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "on" => Some(true),
        "0" | "false" | "off" => Some(false),
        _ => None,
    }
}

pub(super) fn env_override() -> Option<bool> {
    let value = std::env::var("HUTCH_SCREEN_READER").ok();
    parse_env_override(value.as_deref())
}

#[cfg(any(target_os = "linux", test))]
pub(super) fn parse_dbus_bool(raw: &str) -> Option<bool> {
    let lower = raw.to_ascii_lowercase();
    let has_true = lower.contains("true");
    let has_false = lower.contains("false");
    match (has_true, has_false) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => match raw.trim() {
            "1" => Some(true),
            "0" => Some(false),
            _ => None,
        },
    }
}

pub(super) fn parse_bool_word(raw: &str) -> Option<bool> {
    match raw
        .trim()
        .trim_matches(|ch| ch == '"' || ch == '\'')
        .to_ascii_lowercase()
        .as_str()
    {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

#[cfg(any(target_os = "windows", test))]
fn parse_last_bool(raw: &str) -> Option<bool> {
    raw.lines().rev().find_map(parse_bool_word)
}

fn ok(source: &'static str, enabled: bool) -> ProbeResult {
    ProbeResult {
        available: true,
        enabled,
        source,
        error: None,
    }
}

fn fail(error: String) -> ProbeResult {
    ProbeResult {
        available: false,
        enabled: false,
        source: "none",
        error: Some(error),
    }
}

pub(super) fn run_probe() -> ProbeResult {
    if let Some(enabled) = env_override() {
        return ok("env", enabled);
    }
    #[cfg(target_os = "linux")]
    {
        probe_linux_with(&SystemRunner)
    }
    #[cfg(target_os = "macos")]
    {
        probe_macos_with(&SystemRunner)
    }
    #[cfg(target_os = "windows")]
    {
        probe_windows_with(&SystemRunner)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        fail("screen-reader detection is unsupported on this platform".to_string())
    }
}

#[cfg(any(target_os = "linux", test))]
pub(super) fn probe_linux_with(runner: &dyn Runner) -> ProbeResult {
    let mut errors = Vec::new();
    if let Some(value) = probe_linux_dbus(runner, &mut errors) {
        return ok("linux-dbus", value);
    }
    if let Some(value) = probe_linux_gsettings(runner, &mut errors) {
        return ok("linux-gsettings", value);
    }
    fail(if errors.is_empty() {
        "no Linux screen-reader signal was available".to_string()
    } else {
        errors.join("; ")
    })
}

#[cfg(any(target_os = "linux", test))]
fn probe_linux_dbus(runner: &dyn Runner, errors: &mut Vec<String>) -> Option<bool> {
    let gdbus_args = [
        "call",
        "--session",
        "--dest",
        "org.a11y.Bus",
        "--object-path",
        "/org/a11y/bus",
        "--method",
        "org.freedesktop.DBus.Properties.Get",
        "org.a11y.Status",
        "ScreenReaderEnabled",
    ];
    if let Some(value) = probe_dbus(runner, "gdbus", &gdbus_args, "linux-dbus", errors) {
        return Some(value);
    }
    let busctl_args = [
        "--user",
        "get-property",
        "org.a11y.Bus",
        "/org/a11y/bus",
        "org.a11y.Status",
        "ScreenReaderEnabled",
    ];
    if let Some(value) = probe_dbus(runner, "busctl", &busctl_args, "linux-dbus", errors) {
        return Some(value);
    }
    let status_args = [
        "call",
        "--session",
        "--dest",
        "org.a11y.Status",
        "--object-path",
        "/org/a11y/Status",
        "--method",
        "org.freedesktop.DBus.Properties.Get",
        "org.a11y.Status",
        "ScreenReaderEnabled",
    ];
    probe_dbus(runner, "gdbus", &status_args, "linux-dbus", errors)
}

#[cfg(any(target_os = "linux", test))]
fn probe_linux_gsettings(runner: &dyn Runner, errors: &mut Vec<String>) -> Option<bool> {
    for (schema, key) in [
        (
            "org.gnome.desktop.a11y.applications",
            "screen-reader-enabled",
        ),
        ("org.gnome.desktop.interface", "toolkit-accessibility"),
    ] {
        if let Some(value) = probe_gsettings(runner, schema, key, errors) {
            return Some(value);
        }
    }
    None
}

#[cfg(any(target_os = "linux", test))]
fn probe_dbus(
    runner: &dyn Runner,
    program: &str,
    args: &[&str],
    source: &'static str,
    errors: &mut Vec<String>,
) -> Option<bool> {
    match runner.run(program, args, DBUS_TIMEOUT) {
        Ok(output) if output.code == Some(0) => match parse_dbus_bool(&output.stdout) {
            Some(value) => Some(value),
            None => {
                errors.push(format!("{source}: unrecognized output"));
                None
            }
        },
        Ok(output) => {
            errors.push(format!("{program} exited {:?}", output.code));
            None
        }
        Err(error) => {
            errors.push(error);
            None
        }
    }
}

#[cfg(any(target_os = "linux", test))]
fn probe_gsettings(
    runner: &dyn Runner,
    schema: &str,
    key: &str,
    errors: &mut Vec<String>,
) -> Option<bool> {
    match runner.run("gsettings", &["get", schema, key], DBUS_TIMEOUT) {
        Ok(output) if output.code == Some(0) => match parse_bool_word(&output.stdout) {
            Some(value) => Some(value),
            None => {
                errors.push(format!("gsettings: unrecognized {key}"));
                None
            }
        },
        Ok(output) => {
            errors.push(format!("gsettings exited {:?}", output.code));
            None
        }
        Err(error) => {
            errors.push(error);
            None
        }
    }
}

#[cfg(any(target_os = "macos", test))]
pub(super) fn probe_macos_with(runner: &dyn Runner) -> ProbeResult {
    let mut errors = Vec::new();
    for program in ["pgrep", "/usr/bin/pgrep"] {
        match runner.run(program, &["-x", "VoiceOver"], DBUS_TIMEOUT) {
            Ok(output) if output.code == Some(0) => return ok("macos-process", true),
            Ok(output) if output.code == Some(1) => return ok("macos-process", false),
            Ok(output) => errors.push(format!("{program} exited {:?}", output.code)),
            Err(error) => errors.push(error),
        }
    }
    fail(if errors.is_empty() {
        "VoiceOver probe was unavailable".to_string()
    } else {
        errors.join("; ")
    })
}

#[cfg(any(target_os = "windows", test))]
const POWERSHELL_PROBE: &str = "Add-Type -MemberDefinition '[DllImport(\"user32.dll\")] public static extern bool SystemParametersInfo(uint uiAction, uint uiParam, ref bool pvParam, uint fWinIni);' -Name NativeMethods -Namespace Win32; [bool]$enabled = $false; [Win32.NativeMethods]::SystemParametersInfo(0x0046, 0, [ref]$enabled, 0) | Out-Null; if ($enabled) { 'true' } else { 'false' }";

#[cfg(any(target_os = "windows", test))]
pub(super) fn probe_windows_with(runner: &dyn Runner) -> ProbeResult {
    let mut errors = Vec::new();
    match runner.run(
        "powershell",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            POWERSHELL_PROBE,
        ],
        WINDOWS_TIMEOUT,
    ) {
        Ok(output) if output.code == Some(0) => {
            if let Some(value) = parse_last_bool(&output.stdout) {
                return ok("windows-spi", value);
            }
            errors.push("powershell: unrecognized output".to_string());
        }
        Ok(output) => errors.push(format!("powershell exited {:?}", output.code)),
        Err(error) => errors.push(error),
    }
    match runner.run(
        "tasklist",
        &["/FI", "IMAGENAME eq Narrator.exe", "/NH"],
        TASKLIST_TIMEOUT,
    ) {
        Ok(output) if output.code == Some(0) => {
            let enabled = output.stdout.to_ascii_lowercase().contains("narrator.exe");
            ok("windows-spi", enabled)
        }
        Ok(output) => {
            errors.push(format!("tasklist exited {:?}", output.code));
            fail(errors.join("; "))
        }
        Err(error) => {
            errors.push(error);
            fail(errors.join("; "))
        }
    }
}
