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
//! The holder also writes `<app-data>/state/daemon.json` with its pid and port
//! and whether its token is the one in the token file. That file is only a
//! convenience for the refusal message and for clients that want to attach: it
//! holds no secret, it can outlive a crashed holder, and nothing trusts it. The
//! lock is the only authority.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::supervisor::paths;

const LOCK_FILE: &str = "daemon.lock";
const INFO_FILE: &str = "daemon.json";

/// What the daemon that holds a folder wrote about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub pid: u32,
    /// Unknown until the daemon is listening.
    pub port: Option<u16>,
    /// The token is the one in `state/channel-token`, so another client can read
    /// it and attach. A token given by `--token` or the environment is private
    /// to whoever started the daemon.
    pub shareable: bool,
}

/// Why a daemon may not take a folder.
#[derive(Debug)]
pub enum Refusal {
    /// Another daemon holds it; what it said about itself, if readable.
    Occupied(Option<Info>),
    /// The lock could not be taken for a reason other than another holder.
    Unavailable(io::Error),
}

/// The held lock. Dropping it (or the process ending) releases the folder.
pub struct Instance {
    _lock: File,
    info_path: PathBuf,
}

pub fn acquire(app_data: &Path) -> Result<Instance, Refusal> {
    let directory = paths::state_dir(app_data);
    fs::create_dir_all(&directory).map_err(Refusal::Unavailable)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(directory.join(LOCK_FILE))
        .map_err(Refusal::Unavailable)?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Err(Refusal::Occupied(read_info(app_data))),
        Err(TryLockError::Error(error)) => return Err(Refusal::Unavailable(error)),
    }
    let instance = Instance {
        _lock: lock,
        info_path: directory.join(INFO_FILE),
    };
    instance.write(None, false).map_err(Refusal::Unavailable)?;
    Ok(instance)
}

/// `acquire`, with a refusal already worded for the person who ran the command.
pub fn claim(app_data: &Path) -> Result<Instance, String> {
    acquire(app_data).map_err(|refusal| refusal.message(app_data))
}

impl Instance {
    /// Record the port once the daemon is listening.
    pub fn publish(&self, port: u16, shareable: bool) -> io::Result<()> {
        self.write(Some(port), shareable)
    }

    fn write(&self, port: Option<u16>, shareable: bool) -> io::Result<()> {
        let info = Json::object(vec![
            ("pid", Json::from(std::process::id())),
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

/// What a daemon wrote about itself, without taking or checking any lock.
pub fn read_info(app_data: &Path) -> Option<Info> {
    let text = fs::read_to_string(paths::state_dir(app_data).join(INFO_FILE)).ok()?;
    parse_info(&text)
}

fn parse_info(text: &str) -> Option<Info> {
    let value = json::parse(text.trim()).ok()?;
    Some(Info {
        pid: value.get("pid")?.as_u32()?,
        port: value
            .get("port")
            .and_then(Json::as_u64)
            .and_then(|port| u16::try_from(port).ok()),
        shareable: value.get("shareable").and_then(Json::as_bool) == Some(true),
    })
}

impl Refusal {
    /// The sentence a person reads when a daemon will not start.
    pub fn message(&self, app_data: &Path) -> String {
        match self {
            Refusal::Unavailable(error) => format!(
                "cannot take the lock that keeps one daemon on {}: {error}. \
                 A folder on a file system without file locking cannot be shared safely; \
                 use a local --app-data.",
                app_data.display()
            ),
            Refusal::Occupied(info) => occupied_message(app_data, info.as_ref()),
        }
    }
}

fn occupied_message(app_data: &Path, info: Option<&Info>) -> String {
    let who = info.map_or(String::new(), |info| match info.port {
        Some(port) => format!(" (pid {}, port {port})", info.pid),
        None => format!(" (pid {}, still starting)", info.pid),
    });
    let advice = match info {
        Some(Info {
            port: Some(port),
            shareable: true,
            ..
        }) => format!(
            "Connect to it instead: HUTCH_DAEMON_URL=http://127.0.0.1:{port} with the token in {}. \
             Or stop it first, or use another --app-data.",
            paths::state_dir(app_data).join("channel-token").display()
        ),
        _ => "It was started with its own token, usually by another Hutch window, so it cannot \
              be shared. Close that one, use another --app-data, or run one daemon yourself \
              and attach both apps to it (docs/running-hutch.md, section 5)."
            .to_string(),
    };
    format!(
        "another Hutch daemon is already serving this data folder{who}, so this one did not \
         start: two daemons would write the same transcript. {advice}"
    )
}

#[cfg(test)]
mod tests;
