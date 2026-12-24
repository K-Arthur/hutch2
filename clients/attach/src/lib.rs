//! Finding, starting and leaving the daemon that serves a data folder.
//!
//! Shared by the TUI and the desktop app so that opening both works: the second
//! one attaches to the daemon the first one started, instead of starting a second
//! daemon on the same transcript (which the daemon refuses).
//!
//! A client calls [`connect`]. It looks for a daemon it can attach to; if there
//! is one it writes a [`Lease`] so that the daemon keeps running for it, and if
//! there is none it starts one with [`spawn`]. A daemon a client started runs for
//! as long as that client or any client with a lease is there (see the daemon's
//! `channel/leases.rs`), and a client never stops a daemon it did not start.
//!
//! The daemon is started with its output going to `<app-data>/logs/daemon.log`
//! and in a process group of its own. It can outlive the client that started it,
//! so it must not hold that client's pipes: the daemon writes diagnostics to
//! stderr in many places, and a write to a closed pipe panics. The port is read
//! from the record the daemon publishes in `state/daemon.json`.

mod connect;
mod lease;
mod record;
mod role;
mod spawn;

pub use connect::{Connection, connect};
pub use lease::{Lease, others_attached};
pub use record::{Candidate, Record, candidate, read_record, read_token};
pub use role::{Departure, Role, Withdrawn};
pub use spawn::{SpawnError, Spawned, log_path, spawn};

#[cfg(test)]
mod tests;
