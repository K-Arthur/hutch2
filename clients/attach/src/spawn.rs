use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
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
/// `command` must be the daemon itself, not a wrapper around it: readiness is the
/// record the daemon publishes under its own pid, which has to be the child's.
///
/// It runs for this process: `HUTCH_PARENT_PID` names it, so the daemon stops when
/// this process and every client that attached to it have gone. It uses the token
/// file, so that others can attach. Its output goes to the log, not to pipes this
/// process would have to keep open, and it gets its own process group so that a
/// closed terminal does not take it down with this process.
///
/// A daemon that is not serving when this returns an error has been stopped.
pub fn spawn(mut command: Command, app_data: &Path, wait: Duration) -> Result<Spawned, SpawnError> {
    let (scratch, out) = Scratch::open(app_data)?;
    let err = match out.try_clone() {
        Ok(err) => err,
        Err(error) => {
            scratch.discard();
            return Err(SpawnError::Failed(format!(
                "cannot share the daemon's log: {error}"
            )));
        }
    };
    let program = command.get_program().to_string_lossy().into_owned();
    command
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .env_remove("HUTCH_CHANNEL_TOKEN")
        .env("HUTCH_PARENT_PID", std::process::id().to_string());
    detach(&mut command);
    match command.spawn() {
        Ok(child) => wait_ready(child, app_data, scratch, wait),
        // Nothing ran, so there is no output to keep and the last log stays.
        Err(error) => {
            scratch.discard();
            Err(SpawnError::Failed(format!(
                "cannot start {program}: {error}"
            )))
        }
    }
}

fn wait_ready(
    mut child: Child,
    app_data: &Path,
    scratch: Scratch,
    wait: Duration,
) -> Result<Spawned, SpawnError> {
    let deadline = Instant::now() + wait;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Err(scratch.exited(status)),
            Ok(None) => {}
            Err(error) => {
                stop(&mut child);
                return Err(scratch.fail(format!("cannot check the daemon: {error}")));
            }
        }
        match ready(app_data, &child) {
            Some(Ok((port, token))) => return settle(child, scratch, port, token),
            Some(Err(error)) => {
                stop(&mut child);
                return Err(scratch.fail(error));
            }
            None => {}
        }
        if Instant::now() >= deadline {
            stop(&mut child);
            return Err(scratch.fail("the daemon did not start in time".to_string()));
        }
        thread::sleep(POLL);
    }
}

/// The daemon is serving and owns the folder, so its output is the log now.
fn settle(
    mut child: Child,
    scratch: Scratch,
    port: u16,
    token: String,
) -> Result<Spawned, SpawnError> {
    match scratch.keep() {
        Ok(()) => Ok(Spawned { child, port, token }),
        Err(error) => {
            stop(&mut child);
            Err(SpawnError::Failed(format!(
                "cannot put the daemon's log in place: {error}"
            )))
        }
    }
}

/// `Some` once the child has published that it is serving, or published something
/// that means it cannot be used.
fn ready(app_data: &Path, child: &Child) -> Option<Result<(u16, String), String>> {
    let record = read_record(app_data)?;
    // A record from an earlier daemon names another pid.
    if record.pid != child.id() || record.role != "serve" {
        return None;
    }
    let port = record.port?;
    if !record.shareable {
        return Some(Err(
            "the daemon is not using the shared token file, so nothing else could attach to it \
             (is --token set?)"
                .to_string(),
        ));
    }
    Some(match read_token(app_data) {
        Some(token) => Ok((port, token)),
        None => Err("the daemon is serving but its token file is empty".to_string()),
    })
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Where a daemon being started writes until it is known to own the folder.
///
/// It is not the log itself. A start that loses the folder to a daemon that is
/// already running must not truncate that daemon's log (its next write would land
/// past the end and leave a hole) or put its own refusal in it, and a retry loop
/// makes a start every 200 ms.
struct Scratch {
    path: PathBuf,
    log: PathBuf,
}

impl Scratch {
    fn open(app_data: &Path) -> Result<(Self, File), SpawnError> {
        static STARTS: AtomicU32 = AtomicU32::new(0);
        let log = log_path(app_data);
        let name = format!(
            "daemon.log.{}-{}.starting",
            std::process::id(),
            STARTS.fetch_add(1, Ordering::Relaxed)
        );
        let path = log.with_file_name(name);
        let failed = |error: std::io::Error| {
            SpawnError::Failed(format!("cannot open {}: {error}", path.display()))
        };
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(failed)?;
        }
        let file = File::create(&path).map_err(failed)?;
        Ok((Self { path, log }, file))
    }

    /// The daemon owns the folder: what it wrote is the log, replacing the last run's.
    /// A rename, so a daemon that is still writing keeps writing to the same file.
    fn keep(self) -> std::io::Result<()> {
        fs::rename(&self.path, &self.log)
    }

    /// The daemon did not start. What it wrote stays in the log for the person to
    /// read, and the last lines are in the message.
    fn fail(self, message: String) -> SpawnError {
        let suffix = self
            .tail()
            .map(|text| format!(": {text}"))
            .unwrap_or_default();
        match fs::rename(&self.path, &self.log) {
            Ok(()) => SpawnError::Failed(format!("{message}{suffix}")),
            Err(error) => SpawnError::Failed(format!(
                "{message}{suffix} (its output could not be kept in {}: {error})",
                self.log.display()
            )),
        }
    }

    fn exited(self, status: ExitStatus) -> SpawnError {
        let message = format!("the daemon exited ({status})");
        if status.code() != Some(HELD) {
            return self.fail(message);
        }
        // Another command holds the folder. This start was refused and says so; the
        // log belongs to whoever holds it.
        let held = self.tail().unwrap_or(message);
        self.discard();
        SpawnError::Held(held)
    }

    /// What the daemon wrote is not wanted.
    fn discard(self) {
        // Nothing to report to: a leftover scratch file is a few lines.
        let _ = fs::remove_file(&self.path);
    }

    /// The last few lines of what the daemon wrote, on one line.
    fn tail(&self) -> Option<String> {
        // Bytes, not text: one byte that is not UTF-8 must not discard the message.
        let bytes = fs::read(&self.path).ok()?;
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .collect();
        let joined = lines
            .iter()
            .rev()
            .take(8)
            .rev()
            .copied()
            .collect::<Vec<_>>()
            .join("; ");
        // The end of it: that is where the reason is.
        let skip = joined.chars().count().saturating_sub(1000);
        let tail: String = joined.chars().skip(skip).collect();
        (!tail.is_empty()).then_some(tail)
    }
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
