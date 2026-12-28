//! Whether the engine binary has ZeroClaw's plugin host. The binary is the
//! one the supervisor starts, checked against its pin before it runs; the
//! probe asks it for `plugin --help` from a cleared environment, with a time
//! limit, and reads the answer. A build without `plugins-wasm` has no
//! `plugin` command, and clap says so.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use crate::json::Json;
use crate::supervisor::Pin;

const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
/// The ZeroClaw feature that compiles the host with the compiler for the
/// `.wasm` components its registry publishes.
pub const REQUIRED_FEATURE: &str = "plugins-wasm-cranelift";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The binary was built without `plugins-wasm`.
    BuiltWithoutPlugins,
    /// The binary does not match its pin, so it was not run.
    EngineNotVerified,
    /// The binary is not installed.
    EngineMissing,
    /// The probe did not give an answer Hutch can read.
    ProbeFailed,
}

impl Reason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::BuiltWithoutPlugins => "built_without_plugins",
            Self::EngineNotVerified => "engine_not_verified",
            Self::EngineMissing => "engine_missing",
            Self::ProbeFailed => "probe_failed",
        }
    }

    pub fn message(&self) -> &'static str {
        match self {
            Self::BuiltWithoutPlugins => {
                "the ZeroClaw build Hutch runs has no plugin host (it was built without plugins-wasm)"
            }
            Self::EngineNotVerified => {
                "the engine binary does not match its pin, so it was not run"
            }
            Self::EngineMissing => "the engine binary is not installed",
            Self::ProbeFailed => "the engine did not answer the plugin host check",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostStatus {
    pub available: bool,
    pub reason: Option<Reason>,
    pub version: String,
    pub commit: String,
}

impl HostStatus {
    pub fn to_json(&self) -> Json {
        let reason = self.reason.as_ref();
        Json::object(vec![
            ("available", Json::Bool(self.available)),
            (
                "reason",
                reason.map_or(Json::Null, |r| Json::string(r.as_str())),
            ),
            (
                "message",
                reason.map_or(Json::Null, |r| Json::string(r.message())),
            ),
            ("engine_version", Json::string(&self.version)),
            ("engine_commit", Json::string(&self.commit)),
            ("required_feature", Json::string(REQUIRED_FEATURE)),
        ])
    }
}

/// Reads the probe's result. Only a successful run whose help lists the
/// install and list commands counts as a host.
pub fn classify(success: bool, stdout: &str, stderr: &str) -> Result<(), Reason> {
    let help = stdout.to_ascii_lowercase();
    if success && help.contains("install") && help.contains("list") {
        return Ok(());
    }
    let error = stderr.to_ascii_lowercase();
    if error.contains("unrecognized subcommand") && error.contains("plugin") {
        return Err(Reason::BuiltWithoutPlugins);
    }
    Err(Reason::ProbeFailed)
}

type Cache = Mutex<HashMap<(PathBuf, String), Result<(), Reason>>>;

fn cache() -> &'static Cache {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Probes `binary`, which must match `pin`. A pinned binary's answer does not
/// change, so a verdict is kept for the life of the daemon.
pub fn probe(binary: &Path, pin: &Pin, config_dir: &Path) -> HostStatus {
    let key = (binary.to_path_buf(), pin.sha256.clone());
    let cached = cache().lock().ok().and_then(|map| map.get(&key).cloned());
    let verdict = cached.unwrap_or_else(|| {
        let verdict = run_probe(binary, pin, config_dir);
        if !matches!(verdict, Err(Reason::EngineMissing))
            && let Ok(mut map) = cache().lock()
        {
            map.insert(key, verdict.clone());
        }
        verdict
    });
    HostStatus {
        available: verdict.is_ok(),
        reason: verdict.err(),
        version: pin.version.clone(),
        commit: pin.commit.clone(),
    }
}

fn run_probe(binary: &Path, pin: &Pin, config_dir: &Path) -> Result<(), Reason> {
    if !binary.is_file() {
        return Err(Reason::EngineMissing);
    }
    pin.verify(binary).map_err(|_| Reason::EngineNotVerified)?;
    let program = binary.to_string_lossy().to_string();
    let cwd = config_dir
        .parent()
        .unwrap_or(config_dir)
        .to_string_lossy()
        .to_string();
    let args = ["plugin".to_string(), "--help".to_string()];
    let env = [("ZEROCLAW_CONFIG_DIR", config_dir)];
    let finished = crate::skills::script_exec::run(&program, &args, &cwd, &env, PROBE_TIMEOUT)
        .map_err(|_| Reason::ProbeFailed)?;
    if finished.timed_out {
        return Err(Reason::ProbeFailed);
    }
    classify(
        finished.code == Some(0),
        &String::from_utf8_lossy(&finished.stdout),
        &String::from_utf8_lossy(&finished.stderr),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_without_the_plugin_command_is_named() {
        let stderr =
            "error: unrecognized subcommand 'plugin'\n\nUsage: zeroclaw [OPTIONS] <COMMAND>\n";
        assert_eq!(
            classify(false, "", stderr),
            Err(Reason::BuiltWithoutPlugins)
        );
    }

    #[test]
    fn only_help_with_install_and_list_counts_as_a_host() {
        let help = "Manage WASM plugins\n\nCommands:\n  list     List installed\n  install  Install a plugin\n";
        assert_eq!(classify(true, help, ""), Ok(()));
        assert_eq!(
            classify(true, "Usage: zeroclaw\n", ""),
            Err(Reason::ProbeFailed)
        );
        assert_eq!(classify(false, help, ""), Err(Reason::ProbeFailed));
    }

    #[test]
    fn a_missing_binary_is_reported_without_running_anything() {
        let dir = std::env::temp_dir().join(format!("hutch-plugin-host-{}", std::process::id()));
        let status = probe(&dir.join("zeroclaw"), &Pin::zeroclaw_spike(), &dir);
        assert!(!status.available);
        assert_eq!(status.reason, Some(Reason::EngineMissing));
        assert_eq!(status.version, "0.9.0");
    }

    #[test]
    fn a_binary_that_does_not_match_its_pin_is_not_run() {
        let dir = std::env::temp_dir().join(format!("hutch-plugin-pin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("zeroclaw");
        std::fs::write(&fake, b"#!/bin/sh\necho ran > \"$0.ran\"\n").unwrap();
        let status = probe(&fake, &Pin::zeroclaw_spike(), &dir);
        assert_eq!(status.reason, Some(Reason::EngineNotVerified));
        assert!(!dir.join("zeroclaw.ran").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
