use std::env;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::channel::DaemonClient;

pub struct DaemonService {
    child: Child,
    port: u16,
    token: String,
}

impl DaemonService {
    pub fn start(app_data: &Path) -> Result<Self, String> {
        let binary = find_binary();
        let token = local_token();
        let mut child = spawn(&binary, app_data, &token)?;
        let port = match listen_port(&mut child) {
            Ok(port) => port,
            Err(error) => {
                let _ = child.kill();
                return Err(error);
            }
        };
        Ok(Self { child, port, token })
    }

    pub fn client(&self) -> DaemonClient {
        DaemonClient::new(
            format!("http://127.0.0.1:{}", self.port),
            self.token.clone(),
        )
    }

    pub fn shutdown(&mut self) {
        let _ = self
            .client()
            .post("/v1/daemon/shutdown", None, Duration::from_secs(3));
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => thread::sleep(Duration::from_millis(25)),
                Err(_) => break,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn spawn(binary: &Path, app_data: &Path, token: &str) -> Result<Child, String> {
    let mut command = Command::new(binary);
    command
        .arg("serve")
        .arg("--app-data")
        .arg(app_data)
        .arg("--port")
        .arg("0")
        .env("HUTCH_CHANNEL_TOKEN", token)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    if let Some(source) = env::var_os("HUTCH_ZEROCLAW_BIN") {
        command.arg("--source").arg(source);
    }
    if let Some(provider) = env::var_os("HUTCH_PROVIDER") {
        command.arg("--provider").arg(provider);
    }
    if let Some(model) = env::var_os("HUTCH_MODEL") {
        command.arg("--model").arg(model);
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
    let line = match receiver.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(line)) => line,
        Ok(Err(error)) => {
            return Err(format!("cannot read the daemon service handshake: {error}"));
        }
        Err(_) => return Err("the daemon service did not start within 5 s".to_string()),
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

fn find_binary() -> PathBuf {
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
    PathBuf::from("hutch-daemon")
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
