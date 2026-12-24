//! Getting a daemon for the terminal app: use the one at `HUTCH_DAEMON_URL`, attach
//! to one that is already serving this data folder (the desktop app's, or another
//! terminal's), or start one that the other apps can then attach to.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use hutch_attach::Role;

use super::find_daemon_binary;
use crate::channel::DaemonClient;
use crate::model::Problem;

/// How long a daemon this app starts gets to begin serving.
const START_WITHIN: Duration = Duration::from_secs(30);
/// How long a data folder that something else holds is waited for: as long as a
/// daemon another client is still starting may take, so that a terminal opened
/// during that start attaches to it instead of giving up first.
const HELD_FOR: Duration = START_WITHIN;
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// What `connect` is told about the world. Read once, in [`Options::from_env`], so
/// that tests can say what they like without touching the process environment.
pub(super) struct Options {
    /// `HUTCH_DAEMON_URL`: a daemon to use as it is.
    pub url: Option<String>,
    /// `HUTCH_CHANNEL_TOKEN`.
    pub token: Option<String>,
    /// The daemon to start when none is serving.
    pub binary: PathBuf,
    pub held_for: Duration,
    pub start_within: Duration,
}

/// A variable that is set to nothing (`HUTCH_DAEMON_URL=`) is not set.
fn present(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

impl Options {
    pub(super) fn from_env() -> Self {
        Self {
            url: present(env::var("HUTCH_DAEMON_URL").ok()),
            token: present(env::var("HUTCH_CHANNEL_TOKEN").ok()),
            binary: find_daemon_binary(),
            held_for: HELD_FOR,
            start_within: START_WITHIN,
        }
    }
}

pub(super) struct Found {
    pub client: DaemonClient,
    pub role: Role,
    pub base_url: String,
    pub token: String,
}

/// `configure` adds what the daemon needs to be started with (provider, model, engine).
pub(super) fn connect_with(
    app_data: &Path,
    options: &Options,
    configure: impl Fn(&mut Command),
) -> Result<Found, Problem> {
    if let Some(url) = &options.url {
        return explicit(app_data, url, options.token.clone());
    }
    let probe = |port: u16, token: &str| {
        DaemonClient::new("127.0.0.1", port, token)
            .get("/v1/daemon/status", PROBE_TIMEOUT)
            .is_ok()
    };
    let start = || {
        let mut command = Command::new(&options.binary);
        command
            .arg("serve")
            .arg("--app-data")
            .arg(app_data)
            .arg("--port")
            .arg("0");
        configure(&mut command);
        hutch_attach::spawn(command, app_data, options.start_within)
    };
    let connection = hutch_attach::connect(app_data, options.held_for, probe, start)
        .map_err(|message| Problem::new(0, "spawn_failed", message))?;
    let (port, token, role) = connection.into_parts();
    Ok(found(port, token, role))
}

fn found(port: u16, token: String, role: Role) -> Found {
    Found {
        client: DaemonClient::new("127.0.0.1", port, token.clone()),
        role,
        base_url: format!("http://127.0.0.1:{port}"),
        token,
    }
}

/// `HUTCH_DAEMON_URL`: the token is `HUTCH_CHANNEL_TOKEN`, or else the one the
/// daemon keeps in the data folder.
fn explicit(app_data: &Path, url: &str, token: Option<String>) -> Result<Found, Problem> {
    let token = token
        .or_else(|| hutch_attach::read_token(app_data))
        .ok_or_else(|| {
            Problem::new(
                0,
                "no_channel_token",
                format!(
                    "HUTCH_DAEMON_URL is set but there is no token for it. Set HUTCH_CHANNEL_TOKEN, \
                     or point HUTCH_APP_DATA at the daemon's data folder so its token file ({}) is read.",
                    app_data.join("state").join("channel-token").display()
                ),
            )
        })?;
    Ok(Found {
        client: DaemonClient::from_url(url, token.clone())?,
        role: Role::Explicit,
        base_url: url.to_string(),
        token,
    })
}

#[cfg(test)]
mod tests;
