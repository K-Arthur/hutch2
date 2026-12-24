use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Child;

use crate::lease::{Lease, others_attached};
use crate::record::state_dir;

/// How a client came to have its daemon, and so what it may do to it on the way out.
#[derive(Debug)]
pub enum Role {
    /// A daemon the client was told to use (`HUTCH_DAEMON_URL`). Someone else's:
    /// never stopped.
    Explicit,
    /// A daemon that was already serving the folder, with a lease so that it stays
    /// for this client. Someone else's: never stopped, the lease is given back.
    Leased(Lease),
    /// A daemon this client started.
    Owner(Child),
}

/// What leaving did to the daemon.
#[derive(Debug)]
pub enum Departure {
    Nothing,
    /// The lease was given back. The daemon stops itself when the last client goes.
    LetGo,
    /// This client started the daemon and cannot stop it: another client is using
    /// it (it stops itself when the last of them goes), or it could not be told
    /// whether one is. `Some` says what went wrong putting its record back, so that
    /// the caller can report it.
    Left(Option<String>),
    /// This client started the daemon and nobody else is using it: the caller asks
    /// it to stop, waits for `child`, and then calls `withdrawn.finish(&mut child)`,
    /// which removes the record only if the daemon is really gone.
    Stop {
        child: Child,
        withdrawn: Withdrawn,
    },
}

impl Role {
    /// Leave. Only the client that started a daemon may stop it, and only while no
    /// other client is using it.
    ///
    /// The check and the stop are two steps, and a client could attach between
    /// them. So the starter first withdraws the daemon's record
    /// (`state/daemon.json`): a client that looks after that finds nothing to attach
    /// to and waits for the folder, and one that took its lease just before notices
    /// the record has gone (see `connect`) and lets the lease go. The record comes
    /// back if someone turns out to be using the daemon.
    pub fn depart(self, app_data: &Path) -> Departure {
        self.depart_with(app_data, |daemon| others_attached(app_data, daemon))
    }

    /// `others(pid)` says whether another client has a lease on the daemon `pid`.
    pub(crate) fn depart_with(
        self,
        app_data: &Path,
        others: impl FnOnce(u32) -> bool,
    ) -> Departure {
        match self {
            Self::Explicit => Departure::Nothing,
            Self::Leased(lease) => {
                drop(lease);
                Departure::LetGo
            }
            Self::Owner(child) => owner_departs(child, app_data, others),
        }
    }
}

fn owner_departs(child: Child, app_data: &Path, others: impl FnOnce(u32) -> bool) -> Departure {
    // Cannot set the record aside, so cannot be sure that nobody attaches while the
    // daemon stops: leave it. It stops itself once this client and every client with
    // a lease have gone.
    let withdrawn = match Withdrawn::set_aside(app_data) {
        Ok(withdrawn) => withdrawn,
        Err(error) => {
            return Departure::Left(Some(format!(
                "the daemon's record could not be set aside, so it is left running: {error}"
            )));
        }
    };
    if others(child.id()) {
        return Departure::Left(withdrawn.put_back().err().map(|error| {
            format!("the daemon's record could not be put back, so other clients will not find it until it restarts: {error}")
        }));
    }
    Departure::Stop { child, withdrawn }
}

/// The daemon's record, set aside while its starter decides whether to stop it.
/// `finish` removes it once the daemon is gone; in any other case, including a
/// client that returns early or panics, it is put back, so that a daemon that is
/// still serving can be found.
#[derive(Debug)]
pub struct Withdrawn {
    /// `(where it was, where it is)`; none when there was no record.
    moved: Option<(PathBuf, PathBuf)>,
}

impl Withdrawn {
    fn set_aside(app_data: &Path) -> io::Result<Self> {
        let record = state_dir(app_data).join("daemon.json");
        let away = state_dir(app_data).join("daemon.json.leaving");
        match fs::rename(&record, &away) {
            Ok(()) => Ok(Self {
                moved: Some((record, away)),
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self { moved: None }),
            Err(error) => Err(error),
        }
    }

    fn put_back(mut self) -> io::Result<()> {
        match self.moved.take() {
            Some((record, away)) => fs::rename(away, record),
            None => Ok(()),
        }
    }

    /// The caller has asked the daemon to stop and waited for `child`. If the daemon
    /// is gone, the record goes with it. If it is still running (the request failed
    /// or it did not exit in time), the record is put back so that it can be found,
    /// and what happened is returned for the caller to report.
    pub fn finish(mut self, child: &mut Child) -> Option<String> {
        let stopped = matches!(child.try_wait(), Ok(Some(_)));
        let moved = self.moved.take();
        if stopped {
            if let Some((_, away)) = moved {
                // Nothing to report to: a leftover is a few bytes the next daemon ignores.
                let _ = fs::remove_file(away);
            }
            return None;
        }
        let restored = match moved {
            Some((record, away)) => fs::rename(away, record).err(),
            None => None,
        };
        Some(match restored {
            None => "the daemon did not stop when asked; it is still running".to_string(),
            Some(error) => format!(
                "the daemon did not stop when asked, and its record could not be put back, so other clients will not find it: {error}"
            ),
        })
    }
}

impl Drop for Withdrawn {
    fn drop(&mut self) {
        if let Some((record, away)) = self.moved.take() {
            // Not settled: the daemon may still be serving. Nothing to report to if
            // this fails; the daemon removes its own record when it exits.
            let _ = fs::rename(away, record);
        }
    }
}
