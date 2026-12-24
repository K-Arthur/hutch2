//! One daemon per data folder.
//!
//! Two daemons on one folder would append to the same transcript and each
//! supervise an engine. So a command that builds a supervisor first takes an
//! exclusive lock on `<app-data>/state/daemon.lock` and keeps it until it exits.
//! The lock is the standard library's own file lock (no dependency), and the
//! operating system lets go of it when the process ends however it ends, so a
//! daemon that was killed leaves nothing stale behind, which a pid file cannot
//! promise.
//!
//! The holder also writes `<app-data>/state/daemon.json` with its pid, which
//! command it is running, its port and whether its token is the one in the token
//! file. That file is only a convenience for the refusal message: it holds no
//! secret, it can outlive a crashed holder, and nothing trusts it. The lock is
//! the only authority.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::supervisor::paths;

/// The exit status of a `serve` that was refused because another command holds the
/// folder: `EX_TEMPFAIL` from `sysexits.h`, "try again". A client can tell it from a
/// failure of its own. The holder may be a daemon it can attach to, but it may also
/// be `update`, `probe`, or a daemon still starting, so it looks again at the
/// holder's record and waits, and does not attach on the status alone.
pub const OCCUPIED_EXIT: i32 = 75;

const LOCK_FILE: &str = "daemon.lock";
const INFO_FILE: &str = "daemon.json";

/// The command that holds, or asks for, a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Serve,
    Probe,
    Update,
}

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Role::Serve => "serve",
            Role::Probe => "probe",
            Role::Update => "update",
        }
    }

    fn from_name(name: &str) -> Option<Role> {
        [Role::Serve, Role::Probe, Role::Update]
            .into_iter()
            .find(|role| role.name() == name)
    }
}

/// What the command that holds a folder wrote about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub pid: u32,
    pub role: Role,
    /// Unknown until a daemon is listening; a probe or an update never listens.
    pub port: Option<u16>,
    /// The token is the one in `state/channel-token`, so another client can read
    /// it and attach. A token given by `--token` or the environment is private
    /// to whoever started the daemon.
    pub shareable: bool,
}

/// Why a command may not take a folder.
#[derive(Debug)]
pub enum Refusal {
    /// Another command holds it; what it said about itself, if readable and its
    /// process still exists.
    Occupied(Option<Info>),
    /// The file system would not take a lock at all.
    Unsupported(io::Error),
    /// The state folder or its files could not be prepared; already worded.
    State(String),
}

/// The held lock. Dropping it (or the process ending) releases the folder.
pub struct Instance {
    _lock: File,
    info_path: PathBuf,
    role: Role,
}

pub fn acquire(app_data: &Path, role: Role) -> Result<Instance, Refusal> {
    let directory = paths::state_dir(app_data);
    fs::create_dir_all(&directory).map_err(|error| {
        Refusal::State(format!("cannot create {}: {error}", directory.display()))
    })?;
    let lock_path = directory.join(LOCK_FILE);
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .map_err(|error| Refusal::State(format!("cannot open {}: {error}", lock_path.display())))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            let holder = read_info(app_data).filter(|info| pid_alive(info.pid));
            return Err(Refusal::Occupied(holder));
        }
        Err(TryLockError::Error(error)) => return Err(Refusal::Unsupported(error)),
    }
    let instance = Instance {
        _lock: lock,
        info_path: directory.join(INFO_FILE),
        role,
    };
    instance.write(None, false).map_err(|error| {
        Refusal::State(format!(
            "cannot record this run in {}: {error}",
            instance.info_path.display()
        ))
    })?;
    Ok(instance)
}

/// `acquire`, with a refusal already worded for the person who ran the command.
pub fn claim(app_data: &Path, role: Role) -> Result<Instance, String> {
    acquire(app_data, role).map_err(|refusal| refusal.message(app_data, role))
}

/// A value that must be gone before the folder is released. Fields drop in the
/// order they are declared, so `value` is dropped, and its engine stopped, before
/// the instance lets go of the lock.
pub struct Guarded<T> {
    value: T,
    _instance: Instance,
}

impl<T> Deref for Guarded<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T> DerefMut for Guarded<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.value
    }
}

impl Instance {
    /// Hand over what this lock protects, so that the lock cannot be dropped
    /// first by a mistake in the order of local variables.
    pub fn guarding<T>(self, value: T) -> Guarded<T> {
        Guarded {
            value,
            _instance: self,
        }
    }

    /// Record the port once the daemon is listening.
    pub fn publish(&self, port: u16, shareable: bool) -> io::Result<()> {
        self.write(Some(port), shareable)
    }

    fn write(&self, port: Option<u16>, shareable: bool) -> io::Result<()> {
        let info = Json::object(vec![
            ("pid", Json::from(std::process::id())),
            ("role", Json::string(self.role.name())),
            (
                "port",
                port.map_or(Json::Null, |port| Json::from(u32::from(port))),
            ),
            ("shareable", Json::from(shareable)),
        ]);
        paths::write_atomic(&self.info_path, &format!("{info}\n"))
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // Only the record this process wrote: a successor may already have its own.
        let ours = fs::read_to_string(&self.info_path)
            .ok()
            .and_then(|text| parse_info(&text))
            .is_some_and(|info| info.pid == std::process::id());
        if ours {
            let _ = fs::remove_file(&self.info_path);
        }
    }
}

/// What a command wrote about itself, without taking or checking any lock.
pub fn read_info(app_data: &Path) -> Option<Info> {
    let text = fs::read_to_string(paths::state_dir(app_data).join(INFO_FILE)).ok()?;
    parse_info(&text)
}

fn parse_info(text: &str) -> Option<Info> {
    let value = json::parse(text.trim()).ok()?;
    Some(Info {
        pid: value.get("pid")?.as_u32()?,
        // A record whose role cannot be read is not guessed at: it may come from
        // another build, and a wrong guess would send someone to the wrong place.
        role: value
            .get("role")
            .and_then(Json::as_str)
            .and_then(Role::from_name)?,
        port: value
            .get("port")
            .and_then(Json::as_u64)
            .and_then(|port| u16::try_from(port).ok()),
        shareable: value.get("shareable").and_then(Json::as_bool) == Some(true),
    })
}

/// A record whose process is gone describes nobody. Where this cannot be asked
/// of the system it assumes the process is there.
#[cfg(target_os = "linux")]
fn pid_alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(not(target_os = "linux"))]
fn pid_alive(_pid: u32) -> bool {
    true
}

impl Refusal {
    /// The sentence a person reads when `wanted` will not run.
    pub fn message(&self, app_data: &Path, wanted: Role) -> String {
        match self {
            Refusal::State(text) => text.clone(),
            Refusal::Unsupported(error) => format!(
                "cannot take the lock that keeps one daemon on {}: {error}. \
                 A folder on a file system without file locking cannot be shared safely; \
                 use a local --app-data.",
                app_data.display()
            ),
            Refusal::Occupied(info) => occupied_message(app_data, info.as_ref(), wanted),
        }
    }
}

fn holder_phrase(info: Option<&Info>) -> String {
    match info {
        Some(Info {
            role: Role::Serve,
            port: Some(port),
            pid,
            ..
        }) => format!(
            "another Hutch daemon is already serving this data folder (pid {pid}, port {port})"
        ),
        Some(Info {
            role: Role::Serve,
            pid,
            ..
        }) => format!(
            "another Hutch daemon is already serving this data folder (pid {pid}, still starting)"
        ),
        Some(Info { role, pid, .. }) => format!(
            "another `hutch-daemon {}` (pid {pid}) is already using this data folder",
            role.name()
        ),
        None => "another Hutch daemon is already serving this data folder".to_string(),
    }
}

fn advice(app_data: &Path, info: Option<&Info>, wanted: Role) -> String {
    match info {
        Some(Info {
            role: Role::Serve,
            port: Some(port),
            shareable: true,
            ..
        }) if wanted == Role::Serve => format!(
            "Connect to it instead: HUTCH_DAEMON_URL=http://127.0.0.1:{port} \
             HUTCH_CHANNEL_TOKEN=\"$(cat \"{}\")\". Or stop it first, or use another --app-data.",
            paths::state_dir(app_data).join("channel-token").display()
        ),
        Some(Info {
            role: Role::Serve,
            port: None,
            ..
        }) if wanted == Role::Serve => "Try again in a few seconds: once it is listening this \
               message says whether you can connect to it."
            .to_string(),
        Some(Info {
            role: Role::Probe | Role::Update,
            ..
        }) => "Wait for it to finish, then run this again.".to_string(),
        Some(_) if wanted == Role::Serve => {
            "It was started with its own token, usually by another Hutch \
             window, so it cannot be shared. Close that one, use another --app-data, or run one \
             daemon yourself and attach both apps to it (docs/running-hutch.md, section 5)."
                .to_string()
        }
        None if wanted == Role::Serve => {
            "It is not recorded which daemon holds it. If an app started it (usually another \
             Hutch window) it uses its own token and cannot be shared: close that one or use \
             another --app-data. If you started it with `hutch-daemon serve`, attach to it \
             instead with HUTCH_DAEMON_URL and HUTCH_CHANNEL_TOKEN \
             (docs/running-hutch.md, section 5)."
                .to_string()
        }
        _ => "Stop that daemon (or close the app that started it) first and run this again, or \
              use another --app-data."
            .to_string(),
    }
}

fn occupied_message(app_data: &Path, info: Option<&Info>, wanted: Role) -> String {
    let outcome = match wanted {
        Role::Serve => {
            "so this one did not start: two daemons would write the same transcript.".to_string()
        }
        other => format!(
            "so `hutch-daemon {}` did not run: it would write to the same transcript.",
            other.name()
        ),
    };
    format!(
        "{}, {outcome} {}",
        holder_phrase(info),
        advice(app_data, info, wanted)
    )
}

#[cfg(test)]
mod tests;
