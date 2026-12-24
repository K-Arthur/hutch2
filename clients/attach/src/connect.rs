use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use crate::lease::Lease;
use crate::record::{candidate, read_record};
use crate::spawn::{SpawnError, Spawned};

const RETRY: Duration = Duration::from_millis(200);

/// How a client came to have a daemon.
#[derive(Debug)]
pub enum Connection {
    /// A daemon someone else started. Keep the lease for as long as the client
    /// uses it, and never stop this daemon.
    Attached {
        port: u16,
        token: String,
        lease: Lease,
    },
    /// A daemon this client started.
    Started(Spawned),
}

/// Get a daemon for `app_data`: attach to one that is serving, or start one.
///
/// `probe(port, token)` asks a daemon whether it answers with that token (the
/// caller has the HTTP client). `start()` starts one. When the folder is held by
/// something that is not ready (`update`, `probe`, or a daemon still starting)
/// this looks again for up to `wait` before giving up with the holder's message,
/// which also covers two clients starting at the same moment: one wins the folder
/// and the other finds its daemon a moment later.
pub fn connect(
    app_data: &Path,
    wait: Duration,
    mut probe: impl FnMut(u16, &str) -> bool,
    mut start: impl FnMut() -> Result<Spawned, SpawnError>,
) -> Result<Connection, String> {
    let deadline = Instant::now() + wait;
    loop {
        if let Some(found) = candidate(app_data)
            && probe(found.port, &found.token)
        {
            let lease = Lease::take(app_data, found.pid).map_err(|error| {
                format!(
                    "cannot record that this client is using the daemon (pid {}) in {}: {error}",
                    found.pid,
                    app_data.display()
                )
            })?;
            // It may have stopped between the first question and the lease; the
            // lease is what keeps it from now on.
            if probe(found.port, &found.token) {
                return Ok(Connection::Attached {
                    port: found.port,
                    token: found.token,
                    lease,
                });
            }
        }
        let held = match start() {
            Ok(started) => return Ok(Connection::Started(started)),
            Err(SpawnError::Failed(message)) => return Err(message),
            Err(SpawnError::Held(message)) => message,
        };
        if Instant::now() >= deadline || on_a_private_token(app_data) {
            return Err(held);
        }
        thread::sleep(RETRY);
    }
}

/// A daemon is serving on a token of its own (an older desktop build, or
/// `--token`). It stays that way until it stops, so waiting for it to become
/// attachable only delays the holder's message.
fn on_a_private_token(app_data: &Path) -> bool {
    read_record(app_data)
        .is_some_and(|record| record.role == "serve" && record.port.is_some() && !record.shareable)
}
