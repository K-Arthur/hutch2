use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::record::state_dir;

fn leases_dir(app_data: &Path) -> PathBuf {
    state_dir(app_data).join("leases")
}

/// The lease files this process holds. A lease is named for the process, so a
/// second one would be the first one's file, and dropping either would remove it
/// from under the other.
static HELD: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn held() -> MutexGuard<'static, Vec<PathBuf>> {
    // A list of paths cannot be left half-updated by a panic.
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// This process's claim on a daemon it did not start. While it exists the daemon
/// keeps running, even after the client that started it has gone. Dropping it
/// releases the claim.
///
/// One lease per process and data folder: a client that reconnects drops the old
/// one before it takes a new one, and [`Lease::take`] refuses otherwise.
#[derive(Debug)]
pub struct Lease {
    path: PathBuf,
}

impl Lease {
    /// Say that this process is using the daemon `daemon`. The file is written
    /// whole and then renamed, because the daemon reads an empty file as no lease.
    pub fn take(app_data: &Path, daemon: u32) -> io::Result<Self> {
        let folder = leases_dir(app_data);
        fs::create_dir_all(&folder)?;
        // However the folder was spelled, one process has one lease file in it.
        let folder = fs::canonicalize(&folder)?;
        let path = folder.join(std::process::id().to_string());
        let mut held = held();
        if held.contains(&path) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!(
                    "this process already has a lease in {}; drop it before taking another",
                    folder.display()
                ),
            ));
        }
        let temporary = folder.join(format!(".{}.tmp", std::process::id()));
        let written = fs::write(&temporary, format!("{daemon}\n"))
            .and_then(|()| fs::rename(&temporary, &path));
        if let Err(error) = written {
            // Nothing to report to: the daemon sweeps it once this process is gone.
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        held.push(path.clone());
        Ok(Self { path })
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut held = held();
        // Nothing to report to: a file that stays behind is removed by the daemon
        // once this process is gone.
        let _ = fs::remove_file(&self.path);
        held.retain(|path| path != &self.path);
    }
}

/// Whether any other process has a lease on the daemon `daemon`. A client that
/// started the daemon asks this on its way out: with someone else using it, it
/// leaves the daemon running and lets it stop itself when the last of them goes.
///
/// A lease left by a client that crashed counts here too, and the daemon removes it
/// and stops within a second or two, so the worst case is a short delay. A lease
/// that names another daemon, or none, is not counted, as the daemon does not.
pub fn others_attached(app_data: &Path, daemon: u32) -> bool {
    let me = std::process::id();
    let entries = match fs::read_dir(leases_dir(app_data)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return false,
        // Cannot tell, so do not take a daemon down under someone who may be using it.
        Err(_) => return true,
    };
    entries.flatten().any(|entry| {
        let owner = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok());
        if owner.is_none_or(|pid| pid == me) {
            return false;
        }
        match fs::read_to_string(entry.path()) {
            Ok(text) => text.trim().parse::<u32>().ok() == Some(daemon),
            // Its client let go while this was looking.
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            // Cannot tell whose it is: the same reasoning as above.
            Err(_) => true,
        }
    })
}
