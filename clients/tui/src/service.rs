use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::api;
use crate::channel::DaemonClient;
use crate::model::Problem;

/// How long quitting may wait for the daemon, request and exit together.
const SHUTDOWN_BUDGET: Duration = Duration::from_secs(10);
/// The least the daemon gets to exit once it has answered the request. The
/// longest a quit can take is therefore the request timeout plus this, which
/// the line below keeps at 11 seconds or less.
const EXIT_FLOOR: Duration = Duration::from_secs(3);
const _: () = assert!(api::SHUTDOWN_REQUEST_TIMEOUT.as_secs() + EXIT_FLOOR.as_secs() <= 11);

mod connect;
mod launch;
use connect::Options;
use hutch_attach::{Departure, Role, Withdrawn};
use launch::wait_or_kill;

fn configure_command(command: &mut Command, app_data: &Path) {
    if let Some(config) = launch_config(app_data) {
        let cap = engine_cap_env(&config.kind, &config.provider);
        command.arg("--provider").arg(&config.provider);
        command.arg("--model").arg(&config.model);
        if let Some((name, value)) = cap {
            command.env(name, value);
        }
    }
    if let Some(source) = find_zeroclaw_source(app_data) {
        command.arg("--source").arg(source);
    }
}

/// The terminal app's daemon, and what it may do to it on the way out.
///
/// The daemon is shared: this app attaches to one that is already serving the data
/// folder (the desktop app's, or another terminal's) and starts one for the others
/// to attach to when there is none. It stops only a daemon it started, and not
/// while another client is using it.
pub struct ServiceHandle {
    role: Option<Role>,
    client: DaemonClient,
    base_url: String,
    token: String,
    app_data: PathBuf,
}

impl ServiceHandle {
    pub fn connect(app_data: &Path) -> Result<(DaemonClient, Self), Problem> {
        let options = Options::from_env();
        let found = connect::connect_with(app_data, &options, |command| {
            configure_command(command, app_data);
        })?;
        Ok((
            found.client.clone(),
            Self {
                role: Some(found.role),
                client: found.client,
                base_url: found.base_url,
                token: found.token,
                app_data: app_data.to_path_buf(),
            },
        ))
    }

    /// Whether the daemon is someone else's: one at `HUTCH_DAEMON_URL`, or one that
    /// was already serving when this app opened.
    pub fn attached(&self) -> bool {
        matches!(self.role, Some(Role::Explicit | Role::Leased(_)))
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn app_data(&self) -> &Path {
        &self.app_data
    }

    pub fn shutdown(&mut self, client: &DaemonClient) {
        if let Departure::Stop { child, withdrawn } = self.depart() {
            stop(client, child, withdrawn);
        }
    }

    fn depart(&mut self) -> Departure {
        let Some(role) = self.role.take() else {
            return Departure::Nothing;
        };
        let departure = role.depart(&self.app_data);
        if let Departure::Left(Some(problem)) = &departure {
            eprintln!("hutch-tui: {problem}");
        }
        departure
    }
}

impl Drop for ServiceHandle {
    /// Not a clean quit (a panic, say). The daemon this app started is stopped the
    /// same way, so that its engine is not left without a supervisor, unless
    /// another client is using it.
    fn drop(&mut self) {
        if let Departure::Stop { child, withdrawn } = self.depart() {
            stop(&self.client, child, withdrawn);
        }
    }
}

/// Ask the daemon to stop and wait for it, with one budget for the request and the
/// wait together (not the sum of two separate waits) and a floor so that a late
/// answer still leaves time to exit.
fn stop(client: &DaemonClient, mut child: std::process::Child, withdrawn: Withdrawn) {
    let deadline = Instant::now() + SHUTDOWN_BUDGET;
    let _ = api::shutdown_daemon(client);
    wait_or_kill(&mut child, deadline, EXIT_FLOOR);
    if let Some(problem) = withdrawn.finish(&mut child) {
        eprintln!("hutch-tui: {problem}");
    }
}

struct LaunchConfig {
    provider: String,
    model: String,
    kind: String,
}

fn launch_config(app_data: &Path) -> Option<LaunchConfig> {
    let text = std::fs::read_to_string(app_data.join("router.json")).ok()?;
    let router: Value = serde_json::from_str(&text).ok()?;
    let mut provider = router
        .pointer("/bots/default/provider")
        .and_then(Value::as_str)
        .map(str::to_string);
    let mut model = router
        .pointer("/bots/default/model")
        .and_then(Value::as_str)
        .map(str::to_string);
    if provider.is_none() || model.is_none() {
        let rules = router.get("difficulty_rules").and_then(Value::as_array);
        let rule = rules
            .and_then(|items| {
                items
                    .iter()
                    .find(|rule| rule.get("difficulty").and_then(Value::as_str) == Some("standard"))
            })
            .or_else(|| rules.and_then(|items| items.first()));
        provider = provider.or_else(|| {
            rule.and_then(|rule| rule.get("provider"))
                .and_then(Value::as_str)
                .map(str::to_string)
        });
        model = model.or_else(|| {
            rule.and_then(|rule| rule.get("model"))
                .and_then(Value::as_str)
                .map(str::to_string)
        });
    }
    let provider = provider?;
    let model = model?;
    let kind = std::fs::read_to_string(app_data.join("providers").join(format!("{provider}.json")))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|record| {
            record
                .pointer("/provider/kind")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| "openrouter".to_string());
    Some(LaunchConfig {
        provider,
        model,
        kind,
    })
}

fn engine_cap_env(kind: &str, provider: &str) -> Option<(String, String)> {
    let family = match kind {
        "anthropic" => "anthropic",
        "openai" => "openai",
        "openrouter" => "openrouter",
        "ollama" => "ollama",
        "lmstudio" => "lmstudio",
        _ => "custom",
    };
    let alias: String = provider
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    Some((
        format!("ZEROCLAW_providers__models__{family}__{alias}__max_tokens"),
        "4096".to_string(),
    ))
}

fn find_daemon_binary() -> PathBuf {
    if let Some(path) = env::var_os("HUTCH_DAEMON_BIN") {
        return PathBuf::from(path);
    }
    if let Ok(executable) = env::current_exe()
        && let Some(parent) = executable.parent()
    {
        let name = if cfg!(windows) {
            "hutch-daemon.exe"
        } else {
            "hutch-daemon"
        };
        let sibling = parent.join(name);
        if sibling.exists() {
            return sibling;
        }
    }
    if let Some(path) = env::var_os("PATH") {
        for directory in env::split_paths(&path) {
            let candidate = directory.join(if cfg!(windows) {
                "hutch-daemon.exe"
            } else {
                "hutch-daemon"
            });
            if candidate.exists() {
                return candidate;
            }
        }
    }
    PathBuf::from("hutch-daemon")
}

fn find_zeroclaw_source(app_data: &Path) -> Option<PathBuf> {
    if app_data.join("installed.json").exists() {
        return None;
    }
    if let Some(path) = env::var_os("HUTCH_ZEROCLAW_BIN").map(PathBuf::from)
        && path.exists()
    {
        return Some(path);
    }
    if let Some(home) = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")) {
        let cargo = PathBuf::from(home).join(".cargo/bin/zeroclaw");
        if cargo.exists() {
            return Some(cargo);
        }
    }
    let path = env::var_os("PATH")?;
    for directory in env::split_paths(&path) {
        let candidate = directory.join(if cfg!(windows) {
            "zeroclaw.exe"
        } else {
            "zeroclaw"
        });
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

pub fn default_app_data() -> PathBuf {
    if let Some(value) = env::var_os("HUTCH_APP_DATA").filter(|value| !value.is_empty()) {
        return PathBuf::from(value);
    }
    let base = if cfg!(target_os = "macos") {
        env::var_os("HOME")
            .map(|home| PathBuf::from(home).join("Library/Application Support/hutch"))
    } else if cfg!(target_os = "windows") {
        env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("hutch"))
    } else {
        env::var_os("XDG_DATA_HOME")
            .map(|base| PathBuf::from(base).join("hutch"))
            .or_else(|| {
                env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share/hutch"))
            })
    };
    base.unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod handle_tests;
#[cfg(test)]
mod scratch;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_cap_names_match_the_desktop_environment_rule() {
        let (name, value) = engine_cap_env("openrouter", "openrouter-1").expect("env");
        assert_eq!(
            name,
            "ZEROCLAW_providers__models__openrouter__openrouter_1__max_tokens"
        );
        assert_eq!(value, "4096");
    }
}
