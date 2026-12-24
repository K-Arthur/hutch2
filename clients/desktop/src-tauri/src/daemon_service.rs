use std::env;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use hutch_attach::{Connection, Departure, Role, SpawnError, Withdrawn};

use crate::channel::DaemonClient;

/// How long the shutdown request may take before it is given up on.
const SHUTDOWN_REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
/// How long closing the window may wait for the daemon, request and exit together.
const SHUTDOWN_BUDGET: Duration = Duration::from_secs(10);
/// The least the daemon gets to exit once it has answered the shutdown request.
/// So the longest a close can take is the request timeout plus this, which the
/// line below keeps at 11 seconds or less.
const EXIT_FLOOR: Duration = Duration::from_secs(3);
const _: () = assert!(SHUTDOWN_REQUEST_TIMEOUT.as_secs() + EXIT_FLOOR.as_secs() <= 11);
/// How long a daemon this app starts gets to begin serving.
const START_WITHIN: Duration = Duration::from_secs(30);
/// How long a data folder that something else holds is waited for: as long as a
/// daemon another client is still starting may take.
const HELD_FOR: Duration = START_WITHIN;
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

mod exit;
use exit::wait_or_kill;

#[cfg(all(test, unix))]
mod tests;

#[derive(Clone, Debug, Default)]
pub struct LaunchOptions {
    pub source: Option<PathBuf>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub pin_args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// The daemon this app uses, and what it may do to it on the way out.
///
/// The daemon is shared: this app attaches to one that is already serving the data
/// folder (a terminal's, or one started by hand) and starts one for the others to
/// attach to when there is none. It stops only a daemon it started, and not while
/// another client is using it.
pub struct DaemonService {
    role: Option<Role>,
    port: u16,
    token: String,
    app_data: PathBuf,
    /// The daemon's pid, known when this app started it.
    pid: Option<u32>,
}

impl DaemonService {
    /// Start a daemon of this app's own, never attaching to another: the practice
    /// session runs one in a folder of its own.
    pub fn start_with(app_data: &Path, options: LaunchOptions) -> Result<Self, String> {
        let spawned = hutch_attach::spawn(command(app_data, &options), app_data, START_WITHIN)
            .map_err(failure)?;
        Ok(Self::from_connection(
            Connection::Started(spawned),
            app_data,
        ))
    }

    /// Use the daemon that is serving the data folder, or start one. `options` only
    /// matter when this app starts it.
    pub fn connect(app_data: &Path, options: &LaunchOptions) -> Result<Self, String> {
        let probe = |port: u16, token: &str| {
            DaemonClient::new(format!("http://127.0.0.1:{port}"), token)
                .get("/v1/daemon/status", PROBE_TIMEOUT)
                .is_ok()
        };
        let start = || hutch_attach::spawn(command(app_data, options), app_data, START_WITHIN);
        let connection = hutch_attach::connect(app_data, HELD_FOR, probe, start)?;
        Ok(Self::from_connection(connection, app_data))
    }

    fn from_connection(connection: Connection, app_data: &Path) -> Self {
        let pid = match &connection {
            Connection::Started(spawned) => Some(spawned.child.id()),
            Connection::Attached { .. } => None,
        };
        let (port, token, role) = connection.into_parts();
        Self {
            role: Some(role),
            port,
            token,
            app_data: app_data.to_path_buf(),
            pid,
        }
    }

    pub fn client(&self) -> DaemonClient {
        DaemonClient::new(
            format!("http://127.0.0.1:{}", self.port),
            self.token.clone(),
        )
    }

    /// The daemon's pid, when this app started it.
    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    /// Quit. A daemon this app started is stopped unless another client is using
    /// it; one that was attached to is never stopped, its lease is given back.
    pub fn shutdown(&mut self) {
        if let Departure::Stop { child, withdrawn } = self.depart() {
            stop(&self.client(), child, withdrawn);
        }
    }

    /// The daemon no longer answers and the person asked to try again. A daemon this
    /// app started is stopped even while another client holds a lease on it: it
    /// serves nobody now, and a hung one would hold the folder for ever if only a
    /// polite quit were allowed. A daemon this app only attached to is never
    /// stopped: its lease is given back.
    pub fn replace(&mut self) {
        match self.role.take() {
            Some(Role::Owner(mut child)) => ask_to_stop(&self.client(), &mut child),
            other => drop(other),
        }
    }

    fn depart(&mut self) -> Departure {
        let Some(role) = self.role.take() else {
            return Departure::Nothing;
        };
        let departure = role.depart(&self.app_data);
        if let Departure::Left(Some(problem)) = &departure {
            eprintln!("hutch-desktop: {problem}");
        }
        departure
    }
}

impl Drop for DaemonService {
    /// Not a clean quit (a panic, say): the same rules, so that a daemon another
    /// client is using is not taken down. It can wait as long as a quit does, at
    /// most `SHUTDOWN_REQUEST_TIMEOUT` plus `EXIT_FLOOR` (11 seconds).
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Ask the daemon to stop and wait for it, with one budget for the request and the
/// wait together (not the sum of two separate waits) and a floor so that a late
/// answer still leaves time to exit.
fn ask_to_stop(client: &DaemonClient, child: &mut Child) {
    let deadline = Instant::now() + SHUTDOWN_BUDGET;
    let _ = client.post("/v1/daemon/shutdown", None, SHUTDOWN_REQUEST_TIMEOUT);
    wait_or_kill(child, deadline, EXIT_FLOOR);
}

fn stop(client: &DaemonClient, mut child: Child, withdrawn: Withdrawn) {
    ask_to_stop(client, &mut child);
    if let Some(problem) = withdrawn.finish(&mut child) {
        eprintln!("hutch-desktop: {problem}");
    }
}

fn failure(error: SpawnError) -> String {
    match error {
        SpawnError::Held(message) | SpawnError::Failed(message) => message,
    }
}

fn command(app_data: &Path, options: &LaunchOptions) -> Command {
    let mut command = Command::new(find_binary());
    command
        .arg("serve")
        .arg("--app-data")
        .arg(app_data)
        .arg("--port")
        .arg("0")
        .env("HUTCH_APP_DATA", app_data);
    if let Some(source) = options.source.as_deref() {
        command.arg("--source").arg(source);
    }
    if let Some(provider) = options.provider.as_deref() {
        command.arg("--provider").arg(provider);
    }
    if let Some(model) = options.model.as_deref() {
        command.arg("--model").arg(model);
    }
    command.args(&options.pin_args);
    for (name, value) in &options.env {
        command.env(name, value);
    }
    command
}

pub(crate) fn find_binary() -> PathBuf {
    if let Some(path) = env::var_os("HUTCH_DAEMON_BIN")
        && !path.is_empty()
    {
        return PathBuf::from(path);
    }
    let name = if cfg!(windows) {
        "hutch-daemon.exe"
    } else {
        "hutch-daemon"
    };
    find_binary_named(name).unwrap_or_else(|| PathBuf::from(name))
}

pub(crate) fn find_binary_named(name: &str) -> Option<PathBuf> {
    let executable = env::current_exe().ok()?;
    let parent = executable.parent()?;
    let sibling = parent.join(name);
    if sibling.is_file() {
        return Some(sibling);
    }
    if let Some(target) = parent.parent() {
        for profile in ["release", "debug"] {
            let candidate = target.join(profile).join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    for ancestor in parent.ancestors().take(4) {
        for profile in ["release", "debug"] {
            let candidate = ancestor.join("target").join(profile).join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let local = PathBuf::from(name);
    local.is_file().then_some(local)
}
