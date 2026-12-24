use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::record::{read_record, read_token};

/// `hutch-daemon serve` exits with this when another command holds the folder
/// (`EX_TEMPFAIL`, "try again").
const HELD: i32 = 75;

const POLL: Duration = Duration::from_millis(50);

/// A daemon this process started and is ready.
#[derive(Debug)]
pub struct Spawned {
    pub child: Child,
    pub port: u16,
    pub token: String,
}

#[derive(Debug)]
pub enum SpawnError {
    /// Another command holds the folder. It may be a daemon to attach to, or
    /// `update`, `probe` or a daemon still starting: look again and wait.
    Held(String),
    Failed(String),
}

/// `<app-data>/logs/daemon.log`: where the daemon's output goes.
pub fn log_path(app_data: &Path) -> PathBuf {
    app_data.join("logs").join("daemon.log")
}

/// Start the daemon `command` (a `hutch-daemon serve` the caller has set up) so
/// that it can outlive this process, and wait until it is serving.
///
/// It runs for this process: `HUTCH_PARENT_PID` names it, so the daemon stops when
/// this process and every client that attached to it have gone. It uses the token
/// file, so that others can attach. Its output goes to the log, not to pipes this
/// process would have to keep open, and it gets its own process group so that a
/// closed terminal does not take it down with this process.
pub fn spawn(mut command: Command, app_data: &Path, wait: Duration) -> Result<Spawned, SpawnError> {
    let log = log_path(app_data);
    let out = open_log(&log)?;
    let err = out
        .try_clone()
        .map_err(|error| SpawnError::Failed(format!("cannot open {}: {error}", log.display())))?;
    command
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .env_remove("HUTCH_CHANNEL_TOKEN")
        .env("HUTCH_PARENT_PID", std::process::id().to_string());
    detach(&mut command);
    let mut child = command
        .spawn()
        .map_err(|error| SpawnError::Failed(format!("cannot start the daemon: {error}")))?;
    let deadline = Instant::now() + wait;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Err(exited(status, &log)),
            Ok(None) => {}
            Err(error) => {
                stop(&mut child);
                return Err(SpawnError::Failed(format!(
                    "cannot check the daemon: {error}"
                )));
            }
        }
        if let Some(ready) = ready(app_data, &child) {
            return ready.map(|(port, token)| Spawned { child, port, token });
        }
        if Instant::now() >= deadline {
            stop(&mut child);
            return Err(SpawnError::Failed(format!(
                "the daemon did not start in time{}",
                tail_suffix(&log)
            )));
        }
        thread::sleep(POLL);
    }
}

fn open_log(log: &Path) -> Result<File, SpawnError> {
    let failed = |error: std::io::Error| {
        SpawnError::Failed(format!("cannot open {}: {error}", log.display()))
    };
    if let Some(folder) = log.parent() {
        fs::create_dir_all(folder).map_err(failed)?;
    }
    // Truncated each time: what is in it is about this daemon.
    File::create(log).map_err(failed)
}

/// `Some` once the child has published that it is serving, or published something
/// that means it cannot be used.
fn ready(app_data: &Path, child: &Child) -> Option<Result<(u16, String), SpawnError>> {
    let record = read_record(app_data)?;
    // A record from an earlier daemon names another pid.
    if record.pid != child.id() || record.role != "serve" {
        return None;
    }
    let port = record.port?;
    if !record.shareable {
        return Some(Err(SpawnError::Failed(
            "the daemon is not using the shared token file, so nothing else could attach to it \
             (is --token set?)"
                .to_string(),
        )));
    }
    Some(match read_token(app_data) {
        Some(token) => Ok((port, token)),
        None => Err(SpawnError::Failed(
            "the daemon is serving but its token file is empty".to_string(),
        )),
    })
}

fn exited(status: ExitStatus, log: &Path) -> SpawnError {
    let message = format!("the daemon exited ({status}){}", tail_suffix(log));
    if status.code() == Some(HELD) {
        SpawnError::Held(tail(log).unwrap_or(message))
    } else {
        SpawnError::Failed(message)
    }
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// ": <the last lines>" when the log has any.
fn tail_suffix(log: &Path) -> String {
    tail(log)
        .map(|text| format!(": {text}"))
        .unwrap_or_default()
}

/// The last few lines of the daemon's log, on one line.
fn tail(log: &Path) -> Option<String> {
    // Bytes, not text: one byte that is not UTF-8 must not discard the message.
    let bytes = fs::read(log).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let joined: String = lines
        .iter()
        .rev()
        .take(8)
        .rev()
        .copied()
        .collect::<Vec<_>>()
        .join("; ")
        .chars()
        .take(1000)
        .collect();
    (!joined.is_empty()).then_some(joined)
}

#[cfg(unix)]
fn detach(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

#[cfg(windows)]
fn detach(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
}

#[cfg(not(any(unix, windows)))]
fn detach(_command: &mut Command) {}
