//! Clients using a daemon that another client started.
//!
//! A client that attaches to a running daemon writes
//! `<app-data>/state/leases/<pid>` (its own pid as the file name, the daemon's pid
//! as the content) and removes it when it quits. The daemon looks at that folder
//! every second, together with the client that started it, and stops when none of
//! them is there any more.
//!
//! The content ties a lease to one daemon. A client still running when its daemon
//! stops leaves its file behind, and a lease for a daemon that is gone says nothing
//! about the next one on the same folder, so it is not counted. It is left in
//! place, because its writer is alive and may be replacing it at this moment; the
//! writer replaces it when it attaches. Only a file whose process is seen gone is
//! removed, since nobody can be writing that one. A client writes the file whole
//! (a temporary name `.<pid>.tmp`, then a rename), because a name that is not a pid
//! is not a lease; a temporary file whose writer is gone is swept too.
//!
//! This is a file and not a route on the channel so that the client API stays as
//! it is (it is a versioned contract), and so that a lease does not need the
//! channel's token. The file holds no secret.
//!
//! Like the watchdog it uses, it stops a daemon only on proof, and judges a client
//! the way it judges the one that started it: the pid is read in the daemon's own
//! PID namespace, so a client in another namespace must not lease. A process that
//! cannot be checked counts as present, and so does a folder that cannot be read.

use std::fs;
use std::io;
use std::path::Path;

use super::watch::Presence;
use crate::supervisor::paths;

const DIR: &str = "leases";

/// The pids that wrote a lease for `daemon` and are still there, or may be. The
/// files of processes seen gone are removed; failing to remove one changes
/// nothing, since it is not counted either way.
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
        let name = entry.file_name();
        // Anything else in the folder is not a lease and not ours to remove.
        let Some(name) = name.to_str() else { continue };
        if let Some(writer) = temporary_writer(name) {
            if presence(writer) == Presence::Gone {
                let _ = fs::remove_file(entry.path());
            }
            continue;
        }
        let Ok(pid) = name.parse::<u32>() else {
            continue;
        };
        if presence(pid) == Presence::Gone {
            let _ = fs::remove_file(entry.path());
            continue;
        }
        let named = fs::read_to_string(entry.path())
            .ok()
            .and_then(|text| text.trim().parse::<u32>().ok());
        // Empty or for another daemon: not a lease for this one.
        if named == Some(daemon) {
            live.push(pid);
        }
    }
    Ok(live)
}

/// The pid in a temporary lease name, `.<pid>.tmp`.
fn temporary_writer(name: &str) -> Option<u32> {
    name.strip_prefix('.')?.strip_suffix(".tmp")?.parse().ok()
}

/// Whether the daemon still has someone to run for: the client that started it
/// (`parent`, as last seen), or any client holding a lease.
pub(super) fn wanted(
    app_data: &Path,
    daemon: u32,
    parent: Presence,
    presence: impl Fn(u32) -> Presence,
) -> bool {
    // Nothing to look at while the client that started the daemon is there, and a
    // check can be a process spawn on some platforms.
    if parent != Presence::Gone {
        return true;
    }
    match live(app_data, daemon, presence) {
        Ok(live) => !live.is_empty(),
        // Not proof that nobody is there.
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests;
