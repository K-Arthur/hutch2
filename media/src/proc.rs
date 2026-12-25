//! Subprocess helpers: bounded capture, timeouts, PATH resolution and hashes.
//! Every invocation uses an argv array and never a shell.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::error::{EngineError, EngineResult};

const MAX_CAPTURE_BYTES: u64 = 2 * 1024 * 1024;

/// Scheduling niceness for every tool this process starts; 0 leaves it alone.
static CHILD_NICE: AtomicU32 = AtomicU32::new(0);

/// Run FFmpeg, FFprobe and whisper at a lower CPU priority (`nice -n value`,
/// an increment on the host's own niceness,
/// clamped to 19) so a render yields to the daemon, IPC and the user's own
/// work instead of competing with them. `nice` replaces itself with the tool,
/// so the child's pid (and therefore cancel and kill) is unchanged.
pub fn set_child_niceness(value: u32) {
    CHILD_NICE.store(value.min(19), Ordering::Relaxed);
}

/// Whether tools actually start under `nice` (requested, and `nice` exists).
pub fn child_niceness_applied() -> bool {
    CHILD_NICE.load(Ordering::Relaxed) > 0 && nice_binary().is_some()
}

pub fn child_niceness() -> u32 {
    CHILD_NICE.load(Ordering::Relaxed)
}

fn nice_binary() -> Option<&'static PathBuf> {
    static NICE: OnceLock<Option<PathBuf>> = OnceLock::new();
    NICE.get_or_init(|| cfg!(unix).then(|| find_in_path("nice")).flatten())
        .as_ref()
}

/// A `Command` for an engine tool, honouring [`set_child_niceness`]. Always an
/// argv array, never a shell.
pub fn tool_command(program: &Path) -> Command {
    match nice_binary() {
        Some(nice) if CHILD_NICE.load(Ordering::Relaxed) > 0 => {
            let mut command = Command::new(nice);
            command
                .arg("-n")
                .arg(CHILD_NICE.load(Ordering::Relaxed).to_string())
                .arg("--")
                .arg(program);
            command
        }
        _ => Command::new(program),
    }
}

#[derive(Debug, Clone)]
pub struct Captured {
    pub status: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone)]
pub struct BinaryCaptured {
    pub status: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub timed_out: bool,
    pub elapsed_ms: u64,
}

impl BinaryCaptured {
    pub fn success(&self) -> bool {
        !self.timed_out && self.status == Some(0)
    }

    pub fn tail(&self, chars: usize) -> String {
        let trimmed = self.stderr.trim();
        let count = trimmed.chars().count();
        if count <= chars {
            trimmed.to_string()
        } else {
            trimmed.chars().skip(count - chars).collect()
        }
    }
}

impl Captured {
    pub fn success(&self) -> bool {
        !self.timed_out && self.status == Some(0)
    }

    pub fn tail(&self, chars: usize) -> String {
        let text = if self.stderr.trim().is_empty() {
            &self.stdout
        } else {
            &self.stderr
        };
        let trimmed = text.trim();
        let count = trimmed.chars().count();
        if count <= chars {
            trimmed.to_string()
        } else {
            trimmed.chars().skip(count - chars).collect()
        }
    }
}

pub fn run_capture(program: &Path, args: &[String], timeout: Duration) -> EngineResult<Captured> {
    let raw = run_bounded(program, args, timeout, MAX_CAPTURE_BYTES)?;
    Ok(Captured {
        status: raw.status,
        stdout: String::from_utf8_lossy(&raw.stdout).to_string(),
        stderr: raw.stderr,
        timed_out: raw.timed_out,
        elapsed_ms: raw.elapsed_ms,
    })
}

/// Run a tool and capture binary stdout with its own size cap, killing the
/// child if it exceeds `timeout`. Used for PCM pipes where UTF-8 would corrupt.
pub fn run_capture_bytes(
    program: &Path,
    args: &[String],
    timeout: Duration,
    max_stdout_bytes: usize,
) -> EngineResult<BinaryCaptured> {
    run_bounded(program, args, timeout, max_stdout_bytes as u64)
}

fn run_bounded(
    program: &Path,
    args: &[String],
    timeout: Duration,
    max_stdout_bytes: u64,
) -> EngineResult<BinaryCaptured> {
    let started = Instant::now();
    let mut child = tool_command(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            EngineError::new(
                "engine_spawn_failed",
                format!("cannot start {}: {error}", program.display()),
            )
        })?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out_reader = thread::spawn(move || read_bounded_bytes(stdout, max_stdout_bytes));
    let err_reader = thread::spawn(move || read_bounded_bytes(stderr, MAX_CAPTURE_BYTES));
    let (status, timed_out) = wait_child(&mut child, started + timeout);
    let stdout = out_reader.join().unwrap_or_default();
    let stderr = String::from_utf8_lossy(&err_reader.join().unwrap_or_default()).to_string();
    Ok(BinaryCaptured {
        status,
        stdout,
        stderr,
        timed_out,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

fn wait_child(child: &mut std::process::Child, deadline: Instant) -> (Option<i32>, bool) {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return (status.code(), false),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return (None, true);
            }
            Ok(None) => thread::sleep(Duration::from_millis(5)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return (None, false);
            }
        }
    }
}

fn read_bounded_bytes(handle: Option<impl Read>, limit: u64) -> Vec<u8> {
    let Some(handle) = handle else {
        return Vec::new();
    };
    let mut bytes = Vec::new();
    let _ = handle.take(limit).read_to_end(&mut bytes);
    bytes
}

pub fn run_ok(program: &Path, args: &[String], timeout: Duration) -> EngineResult<Captured> {
    let captured = run_capture(program, args, timeout)?;
    if captured.timed_out {
        return Err(EngineError::new(
            "engine_timeout",
            format!(
                "{} timed out after {} ms",
                program.display(),
                timeout.as_millis()
            ),
        ));
    }
    if !captured.success() {
        return Err(EngineError::new(
            "engine_failed",
            format!(
                "{} exited with {:?}: {}",
                program.display(),
                captured.status,
                captured.tail(800)
            ),
        ));
    }
    Ok(captured)
}

pub fn resolve_tool(explicit: Option<&str>, env_key: &str, name: &str) -> EngineResult<PathBuf> {
    if let Some(value) = explicit.map(str::trim).filter(|value| !value.is_empty()) {
        let path = PathBuf::from(value);
        if path.is_file() {
            return Ok(path);
        }
        return Err(EngineError::new(
            format!("{}_missing", name),
            format!("{} does not exist at {}", name, path.display()),
        ));
    }
    if let Some(value) = std::env::var_os(env_key) {
        let path = PathBuf::from(value);
        if path.is_file() {
            return Ok(path);
        }
    }
    if let Some(path) = find_in_path(name) {
        return Ok(path);
    }
    Err(EngineError::new(
        format!("{}_missing", name),
        format!("{name} was not found; set {env_key} or install it"),
    ))
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

pub fn sha256_file(path: &Path) -> EngineResult<String> {
    let mut file = File::open(path).map_err(|error| {
        EngineError::new(
            "file_unreadable",
            format!("cannot read {}: {error}", path.display()),
        )
    })?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|error| {
            EngineError::new(
                "file_unreadable",
                format!("cannot read {}: {error}", path.display()),
            )
        })?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

pub fn file_exists_file(path: &Path) -> bool {
    path.metadata().map(|meta| meta.is_file()).unwrap_or(false)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    /// Field 19 of a `/proc/<pid>/stat` line: the process's nice value.
    fn nice_of(stat: &str) -> i32 {
        let after_name = stat.rsplit(')').next().expect("stat has a name field");
        after_name
            .split_whitespace()
            .nth(16)
            .and_then(|field| field.parse().ok())
            .expect("nice field")
    }

    /// The nice value of a child started by `tool_command`, read from inside it.
    fn child_nice() -> i32 {
        let mut command = tool_command(Path::new("/bin/sh"));
        command.args(["-c", "cat /proc/$$/stat"]);
        let output = command.output().expect("run sh");
        nice_of(&String::from_utf8_lossy(&output.stdout))
    }

    /// One test, because the setting is process-wide and tests run in parallel.
    #[test]
    fn tool_command_runs_children_under_nice_and_keeps_the_pid() {
        if nice_binary().is_none() {
            return;
        }
        let own = nice_of(&std::fs::read_to_string("/proc/self/stat").unwrap());

        set_child_niceness(7);
        assert!(child_niceness_applied());
        // `nice -n N` raises niceness relative to the host's own, up to 19.
        assert_eq!(child_nice(), (own + 7).min(19));

        // `nice` execs the tool, so the pid cancel/kill target is the tool's.
        let mut child = tool_command(Path::new("/bin/sleep"))
            .arg("30")
            .spawn()
            .expect("spawn");
        // `spawn` returns once `nice` is running; wait for its own exec to land.
        let comm_path = format!("/proc/{}/comm", child.id());
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut comm = String::new();
        while comm.trim() != "sleep" && Instant::now() < deadline {
            comm = std::fs::read_to_string(&comm_path).unwrap_or_default();
            thread::sleep(Duration::from_millis(5));
        }
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(
            comm.trim(),
            "sleep",
            "pid must belong to the tool, not nice"
        );

        set_child_niceness(500);
        assert_eq!(child_niceness(), 19, "clamped to the unix range");

        set_child_niceness(0);
        assert!(!child_niceness_applied());
        assert_eq!(child_nice(), own, "zero leaves priority alone");
    }
}
