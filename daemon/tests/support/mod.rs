#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hutch_daemon::sha256;
use hutch_daemon::supervisor::{Pin, SupervisorConfig};

pub const FAKE_ACP: &str = r#"#!/usr/bin/env python3
import json
import os
import sys

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        message = json.loads(line)
    except json.JSONDecodeError:
        continue
    request_id = message.get("id")
    method = message.get("method")
    if method == "initialize":
        print(json.dumps({"jsonrpc": "2.0", "id": request_id, "result": {"agentCapabilities": {}}}), flush=True)
    elif method == "session/new":
        session = "sess-%d-%s" % (os.getpid(), request_id)
        print(json.dumps({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}}), flush=True)
    elif method == "session/stop":
        print(json.dumps({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}}), flush=True)
"#;

pub const SILENT_ACP: &str = r#"#!/usr/bin/env python3
import sys

for line in sys.stdin:
    pass
"#;

pub const STDERR_ACP: &str = r#"#!/usr/bin/env python3
import sys

print("boom: cannot start the agent", file=sys.stderr, flush=True)
sys.exit(3)
"#;

pub const ONE_INIT_ACP: &str = r#"#!/usr/bin/env python3
import json
import sys

answered = False
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        message = json.loads(line)
    except json.JSONDecodeError:
        continue
    if message.get("method") == "initialize" and not answered:
        answered = True
        print(json.dumps({"jsonrpc": "2.0", "id": message.get("id"), "result": {}}), flush=True)
"#;

pub struct TestDir {
    path: PathBuf,
}

impl TestDir {
    pub fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock before epoch")
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("hutch-s1-3-{name}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&path).expect("create test dir");
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn app_data(&self) -> PathBuf {
        self.path.join("app-data")
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

pub fn write_fake(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, body).expect("write fake binary");
    make_executable(&path);
    path
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(path)
        .expect("fake metadata")
        .permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(path, permissions).expect("chmod fake binary");
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) {}

pub fn pin_for(path: &Path, version: &str, commit: &str) -> Pin {
    let size = std::fs::metadata(path).expect("pin metadata").len();
    let digest = sha256::sha256_file(path).expect("hash pin file");
    Pin::new(version, commit, size, &digest).expect("valid pin")
}

pub fn config(
    app_data: PathBuf,
    binary: Option<PathBuf>,
    pin: Pin,
    start_timeout: Duration,
) -> SupervisorConfig {
    let mut config = SupervisorConfig::new(app_data);
    config.binary = binary;
    config.pin = pin;
    config.start_timeout = start_timeout;
    config.health_interval = Duration::from_secs(30);
    config.health_timeout = Duration::from_millis(300);
    config.stop_grace = Duration::from_millis(500);
    config.restart_backoff = Duration::from_millis(50);
    config.max_restarts = 2;
    config
}

pub fn wait_until(timeout: Duration, mut predicate: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if predicate() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    predicate()
}

#[cfg(unix)]
pub fn kill_child(pid: u32) {
    let status = std::process::Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status()
        .expect("run kill");
    assert!(status.success(), "kill -9 {pid} failed");
}
