use std::env;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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

mod launch;
use launch::{drain, read_listening_port, read_stderr, wait_or_kill};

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

fn spawn_local(app_data: &Path) -> Result<(DaemonClient, ServiceHandle), Problem> {
    let token = local_token();
    let binary = find_daemon_binary();
    let mut command = Command::new(&binary);
    command
        .arg("serve")
        .arg("--app-data")
        .arg(app_data)
        .arg("--port")
        .arg("0")
        .env("HUTCH_CHANNEL_TOKEN", &token)
        .env("HUTCH_PARENT_PID", std::process::id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_command(&mut command, app_data);
    let mut child = command.spawn().map_err(|error| {
        Problem::new(
            0,
            "spawn_failed",
            format!("cannot start {}: {error}", binary.display()),
        )
    })?;
    let port = match read_listening_port(&mut child) {
        Ok(port) => port,
        Err(problem) => {
            let _ = child.kill();
            let _ = child.wait();
            let detail = read_stderr(&mut child);
            let message = if detail.is_empty() {
                problem.message
            } else {
                format!("{}: {detail}", problem.message)
            };
            return Err(Problem::new(0, "spawn_failed", message));
        }
    };
    if let Some(stderr) = child.stderr.take() {
        drain(stderr);
    }
    let base_url = format!("http://127.0.0.1:{port}");
    let client = DaemonClient::new("127.0.0.1", port, token.clone());
    Ok((
        client,
        ServiceHandle {
            child: Some(child),
            attached: false,
            base_url,
            token,
            app_data: app_data.to_path_buf(),
        },
    ))
}

pub struct ServiceHandle {
    child: Option<Child>,
    attached: bool,
    base_url: String,
    token: String,
    app_data: PathBuf,
}

impl ServiceHandle {
    pub fn connect(app_data: &Path) -> Result<(DaemonClient, Self), Problem> {
        if let Ok(url) = env::var("HUTCH_DAEMON_URL") {
            let token = env::var("HUTCH_CHANNEL_TOKEN").unwrap_or_default();
            let client = DaemonClient::from_url(&url, token.clone())?;
            return Ok((
                client,
                Self {
                    child: None,
                    attached: true,
                    base_url: url,
                    token,
                    app_data: app_data.to_path_buf(),
                },
            ));
        }
        spawn_local(app_data)
    }

    pub fn attached(&self) -> bool {
        self.attached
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
        if self.attached {
            return;
        }
        let Some(mut child) = self.child.take() else {
            return;
        };
        // One budget for the request and the wait together (not the sum of two
        // separate waits), with a floor so a late answer still leaves time to exit.
        let deadline = Instant::now() + SHUTDOWN_BUDGET;
        let _ = api::shutdown_daemon(client);
        wait_or_kill(&mut child, deadline, EXIT_FLOOR);
    }
}

impl Drop for ServiceHandle {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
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

fn local_token() -> String {
    if let Some(token) = read_urandom_hex() {
        return token;
    }
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    format!("{:016x}{:016x}", std::process::id(), millis)
}

fn read_urandom_hex() -> Option<String> {
    let mut bytes = [0u8; 32];
    let mut file = File::open("/dev/urandom").ok()?;
    file.read_exact(&mut bytes).ok()?;
    let mut text = String::with_capacity(64);
    for byte in bytes {
        text.push_str(&format!("{byte:02x}"));
    }
    Some(text)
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
mod tests {
    use super::*;

    #[test]
    fn local_token_is_long_enough_for_the_channel() {
        let token = local_token();
        assert!(token.len() >= 32);
    }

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
