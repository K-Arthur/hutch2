use std::env;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::channel::DaemonClient;

/// How long the shutdown request may take before it is given up on.
const SHUTDOWN_REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
/// How long closing the window may wait for the daemon, request and exit together.
const SHUTDOWN_BUDGET: Duration = Duration::from_secs(10);
/// The least the daemon gets to exit once it has answered the shutdown request.
/// So the longest a close can take is the request timeout plus this, which the
/// line below keeps at 11 seconds or less.
const EXIT_FLOOR: Duration = Duration::from_secs(3);
const _: () = assert!(SHUTDOWN_REQUEST_TIMEOUT.as_secs() + EXIT_FLOOR.as_secs() <= 11);

mod exit;
mod stderr;
use exit::wait_or_kill;
use stderr::{drain, read_stderr, with_stderr};

#[derive(Clone, Debug, Default)]
pub struct LaunchOptions {
    pub source: Option<PathBuf>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub pin_args: Vec<String>,
    pub env: Vec<(String, String)>,
}

pub struct DaemonService {
    child: Child,
    port: u16,
    token: String,
}

impl DaemonService {
    pub fn start(app_data: &Path) -> Result<Self, String> {
        let mut options = LaunchOptions::default();
        if let Some(source) = env::var_os("HUTCH_ZEROCLAW_BIN") {
            options.source = Some(PathBuf::from(source));
        }
        options.provider = env::var("HUTCH_PROVIDER").ok();
        options.model = env::var("HUTCH_MODEL").ok();
        Self::start_with(app_data, options)
    }

    pub fn start_with(app_data: &Path, options: LaunchOptions) -> Result<Self, String> {
        let binary = find_binary();
        let token = local_token();
        let mut child = spawn(&binary, app_data, &token, &options)?;
        let port = match listen_port(&mut child) {
            Ok(port) => port,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let detail = read_stderr(&mut child);
                return Err(with_stderr(error, &detail));
            }
        };
        if let Some(stderr) = child.stderr.take() {
            drain(stderr);
        }
        Ok(Self { child, port, token })
    }

    pub fn client(&self) -> DaemonClient {
        DaemonClient::new(
            format!("http://127.0.0.1:{}", self.port),
            self.token.clone(),
        )
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn shutdown(&mut self) {
        // One budget for the request and the wait together (not the sum of two
        // separate waits), with a floor so a late answer still leaves time to exit.
        let deadline = Instant::now() + SHUTDOWN_BUDGET;
        let _ = self
            .client()
            .post("/v1/daemon/shutdown", None, SHUTDOWN_REQUEST_TIMEOUT);
        wait_or_kill(&mut self.child, deadline, EXIT_FLOOR);
    }
}

fn spawn(
    binary: &Path,
    app_data: &Path,
    token: &str,
    options: &LaunchOptions,
) -> Result<Child, String> {
    let mut command = Command::new(binary);
    command
        .arg("serve")
        .arg("--app-data")
        .arg(app_data)
        .arg("--port")
        .arg("0")
        .env("HUTCH_CHANNEL_TOKEN", token)
        .env("HUTCH_PARENT_PID", std::process::id().to_string())
        .env("HUTCH_APP_DATA", app_data)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(source) = options.source.as_deref() {
        command.arg("--source").arg(source);
    }
    if let Some(provider) = options.provider.as_deref() {
        command.arg("--provider").arg(provider);
    }
    if let Some(model) = options.model.as_deref() {
        command.arg("--model").arg(model);
    }
    command.args(&options.pin_args);
    for (name, value) in &options.env {
        command.env(name, value);
    }
    command
        .spawn()
        .map_err(|error| format!("cannot start {}: {error}", binary.display()))
}

fn listen_port(child: &mut Child) -> Result<u16, String> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "the daemon service has no stdout".to_string())?;
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        let result = reader.read_line(&mut line).map(|_| line);
        let _ = sender.send(result);
    });
    let line = match receiver.recv_timeout(Duration::from_secs(30)) {
        Ok(Ok(line)) => line,
        Ok(Err(error)) => {
            return Err(format!("cannot read the daemon service handshake: {error}"));
        }
        Err(_) => return Err("the daemon service did not start within 30 s".to_string()),
    };
    let value: Value = serde_json::from_str(line.trim())
        .map_err(|error| format!("the daemon service sent no listening line: {error}"))?;
    if value.get("event").and_then(Value::as_str) != Some("listening") {
        return Err(format!(
            "the daemon service did not report listening: {}",
            line.trim()
        ));
    }
    value
        .get("port")
        .and_then(Value::as_u64)
        .and_then(|port| u16::try_from(port).ok())
        .ok_or_else(|| "the daemon service reported no port".to_string())
}

impl Drop for DaemonService {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(crate) fn find_binary() -> PathBuf {
    if let Some(path) = env::var_os("HUTCH_DAEMON_BIN")
        && !path.is_empty()
    {
        return PathBuf::from(path);
    }
    let name = if cfg!(windows) {
        "hutch-daemon.exe"
    } else {
        "hutch-daemon"
    };
    find_binary_named(name).unwrap_or_else(|| PathBuf::from(name))
}

pub(crate) fn find_binary_named(name: &str) -> Option<PathBuf> {
    let executable = env::current_exe().ok()?;
    let parent = executable.parent()?;
    let sibling = parent.join(name);
    if sibling.is_file() {
        return Some(sibling);
    }
    if let Some(target) = parent.parent() {
        for profile in ["release", "debug"] {
            let candidate = target.join(profile).join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    for ancestor in parent.ancestors().take(4) {
        for profile in ["release", "debug"] {
            let candidate = ancestor.join("target").join(profile).join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let local = PathBuf::from(name);
    local.is_file().then_some(local)
}

fn local_token() -> String {
    if let Some(token) = from_urandom() {
        return token;
    }
    format!("{:016x}{:016x}", std::process::id(), now_millis())
}

#[cfg(unix)]
fn from_urandom() -> Option<String> {
    let mut bytes = [0u8; 32];
    let mut file = std::fs::File::open("/dev/urandom").ok()?;
    file.read_exact(&mut bytes).ok()?;
    Some(hex(&bytes))
}

#[cfg(not(unix))]
fn from_urandom() -> Option<String> {
    None
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

fn now_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0)
}
