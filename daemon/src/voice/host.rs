//! Lazy supervision of the private `hutch-voice` stdio host process.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const MAX_LOG_BYTES: u64 = 1_048_576;
const STOP_TIMEOUT: Duration = Duration::from_millis(750);

pub fn resolve_binary(app_data: &Path) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("HUTCH_VOICE_BIN") {
        let path = PathBuf::from(path);
        return path.is_file().then_some(path);
    }
    let name = if cfg!(windows) {
        "hutch-voice.exe"
    } else {
        "hutch-voice"
    };
    let installed = app_data.join("voice").join("bin").join(name);
    if installed.is_file() {
        return Some(installed);
    }
    let exe = std::env::current_exe().ok()?;
    let sibling = exe.parent()?.join(name);
    if sibling.is_file() {
        return Some(sibling);
    }
    let workspace_bin = exe.parent()?.parent()?.join(name);
    workspace_bin.is_file().then_some(workspace_bin)
}

pub fn log_path(app_data: &Path) -> PathBuf {
    app_data.join("logs").join("voice.log")
}

fn open_log(app_data: &Path) -> Result<std::fs::File, String> {
    let path = log_path(app_data);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let oversized = std::fs::metadata(&path)
        .map(|metadata| metadata.len() > MAX_LOG_BYTES)
        .unwrap_or(false);
    if oversized {
        std::fs::File::create(&path).map_err(|error| error.to_string())?;
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|error| error.to_string())
}

pub struct HostProcess {
    child: Child,
    stdin: Mutex<Option<ChildStdin>>,
    reader: Option<JoinHandle<()>>,
}

impl HostProcess {
    pub fn spawn(
        binary: &Path,
        app_data: &Path,
        on_line: Arc<dyn Fn(String) + Send + Sync>,
        on_closed: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        let log = open_log(app_data)?;
        let mut child = Command::new(binary)
            .arg("--app-data")
            .arg(app_data)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(log))
            .spawn()
            .map_err(|error| format!("cannot spawn {}: {error}", binary.display()))?;
        let stdin = child
            .stdin
            .take()
            .ok_or("voice host stdin is unavailable")?;
        let stdout = child
            .stdout
            .take()
            .ok_or("voice host stdout is unavailable")?;
        let reader = thread::spawn(move || {
            let lines = BufReader::new(stdout).lines();
            for line in lines {
                let Ok(line) = line else {
                    break;
                };
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    on_line(trimmed.to_string());
                }
            }
            on_closed();
        });
        Ok(Self {
            child,
            stdin: Mutex::new(Some(stdin)),
            reader: Some(reader),
        })
    }

    pub fn send(&self, line: &str) -> Result<(), String> {
        let mut guard = lock(&self.stdin);
        let Some(stdin) = guard.as_mut() else {
            return Err("voice host stdin is closed".to_string());
        };
        stdin
            .write_all(line.as_bytes())
            .and_then(|_| stdin.flush())
            .map_err(|error| error.to_string())
    }

    pub fn close_stdin(&self) {
        lock(&self.stdin).take();
    }

    pub fn stop(mut self) {
        self.stop_inner();
    }

    pub fn background_stop(self) {
        thread::spawn(move || {
            let mut owned = self;
            owned.stop_inner();
        });
    }

    fn stop_inner(&mut self) {
        self.close_stdin();
        let deadline = Instant::now() + STOP_TIMEOUT;
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = self.child.kill();
                        let _ = self.child.wait();
                        break;
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    break;
                }
            }
        }
        if let Some(handle) = self.reader.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for HostProcess {
    fn drop(&mut self) {
        self.close_stdin();
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
