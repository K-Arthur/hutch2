//! Clients using a daemon that another client started.
//!
//! A client that attaches to a running daemon writes
//! `<app-data>/state/leases/<pid>` (its own pid as the file name, the daemon's pid
//! as the content) and removes it when it quits. The daemon looks at that folder
//! every second, together with the client that started it, and stops when none of
//! them is there any more.
//!
//! The content ties a lease to one daemon. A client that is still running when its
//! daemon stops leaves its file behind, and a lease for a daemon that is gone says
//! nothing about the next one on the same folder: it is not counted and is removed.
//! A file left by a client that crashed is removed once its process is seen gone. A
//! client writes the file whole (a temporary name, then a rename), because a name
//! that is not a pid is not a lease.
//!
//! This is a file and not a route on the channel so that the client API stays as
//! it is (it is a versioned contract), and so that a lease does not need the
//! channel's token. The file holds no secret.
//!
//! Like the watchdog it uses, it stops a daemon only on proof. A process that
//! cannot be checked counts as present, and so does a folder that cannot be read.

use std::fs;
use std::io;
use std::path::Path;

use super::watch::Presence;
use crate::supervisor::paths;

const DIR: &str = "leases";

/// The pids that wrote a lease for `daemon` and are still there, or may be. A
/// lease for another daemon, or whose process is seen gone, is removed; failing to
/// remove it changes nothing, since it is not counted either way.
fn live(app_data: &Path, daemon: u32, presence: impl Fn(u32) -> Presence) -> io::Result<Vec<u32>> {
    let entries = match fs::read_dir(paths::state_dir(app_data).join(DIR)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut live = Vec::new();
    for entry in entries {
        // An entry that cannot be read is not proof of a lease. Stopping the scan
        // there would let one bad entry keep a daemon running for good.
        let Ok(entry) = entry else { continue };
        // Anything that is not a pid is not a lease, and is not ours to remove.
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        let named = fs::read_to_string(entry.path())
            .ok()
            .and_then(|text| text.trim().parse::<u32>().ok());
        match named {
            Some(named) if named != daemon => {
                let _ = fs::remove_file(entry.path());
                continue;
            }
            Some(_) => {}
            // Empty or unreadable: not a lease this daemon can read, and not ours
            // to remove.
            None => continue,
        }
        match presence(pid) {
            Presence::Gone => {
                let _ = fs::remove_file(entry.path());
            }
            Presence::Alive | Presence::Unknown => live.push(pid),
        }
    }
    Ok(live)
}

/// Whether the daemon still has someone to run for: the client that started it
/// (`parent`, as last seen), or any client holding a lease.
pub(super) fn wanted(
    app_data: &Path,
    daemon: u32,
    parent: Presence,
    presence: impl Fn(u32) -> Presence,
) -> bool {
    let others_there = match live(app_data, daemon, presence) {
        Ok(live) => !live.is_empty(),
        // Not proof that nobody is there.
        Err(_) => true,
    };
    parent != Presence::Gone || others_there
}

#[cfg(test)]
mod tests;
