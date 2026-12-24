//! One daemon per data folder, checked with the real binary.
//!
//! Two daemons on one folder would both append to the same transcript and both
//! supervise an engine, so the second must refuse to start, say who holds the
//! folder, and leave the first untouched. A daemon that dies without cleaning up
//! must not block the next one.

#[path = "support/mod.rs"]
mod support;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use support::TestDir;

const TOKEN: &str = "single-daemon-test-token";

/// A daemon this test started. It is killed when the guard drops, so a failing
/// assertion cannot leave one running.
struct Daemon(Child);

impl Deref for Daemon {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.0
    }
}

impl DerefMut for Daemon {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.0
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// `token`: the token to start it with, or `None` to use the folder's token file.
fn spawn_with(app_data: &Path, token: Option<&str>) -> Daemon {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hutch-daemon"));
    command
        .args(["serve", "--port", "0", "--no-health", "--app-data"])
        .arg(app_data)
        .env_remove("HUTCH_PARENT_PID")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    match token {
        Some(token) => command.env("HUTCH_CHANNEL_TOKEN", token),
        None => command.env_remove("HUTCH_CHANNEL_TOKEN"),
    };
    Daemon(command.spawn().expect("start hutch-daemon"))
}

fn spawn(app_data: &Path) -> Daemon {
    spawn_with(app_data, Some(TOKEN))
}

/// The port from the `listening` line a daemon prints once it serves.
fn listening_port(child: &mut Child) -> u16 {
    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .expect("read the listening line");
    // Keep reading until the daemon exits, so a later line on stdout cannot meet a
    // closed pipe and fail a test for a reason unrelated to the lock.
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut reader, &mut std::io::sink());
    });
    let value = hutch_daemon::json::parse(line.trim()).unwrap_or_else(|error| {
        panic!("the daemon did not print a listening line: {line:?} ({error})")
    });
    let port = value.get("port").and_then(|port| port.as_u64());
    u16::try_from(port.expect("a port")).expect("a port number")
}

fn http(port: u16, token: &str, method: &str, path: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).expect("send");
    let mut reply = String::new();
    let _ = stream.read_to_string(&mut reply);
    reply
}

fn healthy(port: u16) -> bool {
    http(port, TOKEN, "GET", "/healthz").starts_with("HTTP/1.1 200")
}

fn wait_for_exit(child: &mut Child, seconds: u64) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait().expect("try_wait") {
            return Some(status);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    None
}

fn stderr_of(child: &mut Child) -> String {
    let mut text = String::new();
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_string(&mut text);
    }
    text
}

/// Ask a daemon to stop and wait for it to go.
fn stop(daemon: &mut Daemon, port: u16, token: &str) {
    let _ = http(port, token, "POST", "/v1/daemon/shutdown");
    assert!(
        wait_for_exit(daemon, 10).is_some(),
        "the daemon did not stop when asked"
    );
}

/// Start a second daemon on a held folder and return how it ended.
fn refused(app_data: &Path, token: Option<&str>) -> (std::process::ExitStatus, String) {
    let mut second = spawn_with(app_data, token);
    let status = wait_for_exit(&mut second, 15).expect("the second daemon must refuse, not serve");
    (status, stderr_of(&mut second))
}

#[test]
fn a_second_daemon_on_the_same_data_folder_is_refused_and_the_first_is_untouched() {
    let dir = TestDir::new("single-daemon-refused");
    let mut first = spawn(&dir.app_data());
    let port = listening_port(&mut first);

    let (status, message) = refused(&dir.app_data(), Some(TOKEN));
    assert!(!status.success(), "it exited cleanly: {message}");
    assert_eq!(
        status.code(),
        Some(75),
        "a refusal because the folder is held has its own status, so a client can tell it \
         from a failure and attach instead: {message}"
    );
    assert!(message.contains("already serving"), "{message}");
    assert!(
        message.contains(&port.to_string()),
        "the message names the daemon that holds the folder: {message}"
    );
    assert!(
        message.contains("cannot be shared") && !message.contains("HUTCH_DAEMON_URL"),
        "a daemon with its own token cannot be attached to, so do not offer it: {message}"
    );
    assert!(healthy(port), "the first one is untouched");
    stop(&mut first, port, TOKEN);
}

#[test]
fn the_refusal_offers_to_connect_when_the_holder_uses_the_shared_token() {
    let dir = TestDir::new("single-daemon-shared");
    let mut first = spawn_with(&dir.app_data(), None);
    let port = listening_port(&mut first);

    let (status, message) = refused(&dir.app_data(), None);
    assert!(!status.success(), "it exited cleanly: {message}");
    assert!(
        message.contains(&format!("HUTCH_DAEMON_URL=http://127.0.0.1:{port}")),
        "{message}"
    );
    assert!(message.contains("channel-token"), "{message}");
    assert!(!message.contains("cannot be shared"), "{message}");

    let token = std::fs::read_to_string(dir.app_data().join("state").join("channel-token"))
        .expect("the token file the message points to");
    stop(&mut first, port, token.trim());
}

#[test]
fn a_daemon_that_dies_without_cleanup_leaves_no_stale_lock() {
    let dir = TestDir::new("single-daemon-crash");
    let mut first = spawn(&dir.app_data());
    let _ = listening_port(&mut first);
    first.kill().expect("kill -9 the first daemon");
    first.wait().expect("reap");

    let mut next = spawn(&dir.app_data());
    let port = listening_port(&mut next);
    assert!(
        healthy(port),
        "a daemon killed without cleanup must not block the next one"
    );
    stop(&mut next, port, TOKEN);
}

#[test]
fn a_stopped_daemon_releases_the_folder_and_other_folders_are_never_blocked() {
    let one = TestDir::new("single-daemon-one");
    let two = TestDir::new("single-daemon-two");
    let mut a = spawn(&one.app_data());
    let a_port = listening_port(&mut a);
    let mut b = spawn(&two.app_data());
    let b_port = listening_port(&mut b);
    assert_ne!(a_port, b_port, "two folders, two daemons, side by side");
    let record = one.app_data().join("state").join("daemon.json");
    assert!(record.exists(), "a running daemon records itself");

    stop(&mut a, a_port, TOKEN);
    assert!(
        !record.exists(),
        "a daemon that stopped cleanly removes its record"
    );
    let mut again = spawn(&one.app_data());
    let again_port = listening_port(&mut again);
    assert!(healthy(again_port));
    stop(&mut again, again_port, TOKEN);
    stop(&mut b, b_port, TOKEN);
}

#[test]
fn update_still_refuses_when_the_supervisor_state_names_a_live_process() {
    // A daemon from a build that predates the lock holds no lock, but it did
    // record its pid, and update must not replace its engine underneath it.
    let dir = TestDir::new("single-daemon-update");
    let state = dir.app_data().join("state");
    std::fs::create_dir_all(&state).expect("state dir");
    let record = format!("{{\"pid\":{}}}", std::process::id());
    std::fs::write(state.join("supervisor.json"), record).expect("supervisor.json");

    let output = Command::new(env!("CARGO_BIN_EXE_hutch-daemon"))
        .args(["update", "--source", "/nonexistent/engine", "--app-data"])
        .arg(dir.app_data())
        .output()
        .expect("run update");
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "update ran: {message}");
    assert!(message.contains("already running as pid"), "{message}");
}
