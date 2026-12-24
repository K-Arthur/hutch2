//! What the desktop does to a daemon it shares with other clients. A stand-in
//! channel answers and records what it is asked, and stand-in daemons are `sleep`
//! processes, so nothing here needs the real daemon.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use hutch_attach::{Connection, Spawned};

use super::*;

/// A scratch data folder that is removed when the test ends.
struct Folder(PathBuf);

impl Deref for Folder {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn folder(name: &str) -> Folder {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "hutch-desktop-svc-{name}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(path.join("state")).expect("state");
    Folder(path)
}

/// A stand-in daemon channel: answers 200 to everything, records the first line of
/// each request, and, once it sees a shutdown request, stops `daemon` as the real
/// one would.
struct Channel {
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
}

fn channel(daemon: Option<u32>) -> Channel {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("address").port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&seen);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut buffer = [0u8; 2048];
            let read = stream.read(&mut buffer).unwrap_or(0);
            let text = String::from_utf8_lossy(&buffer[..read]).into_owned();
            let line = text.lines().next().unwrap_or("").to_string();
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
            );
            let shutdown = line.contains("/v1/daemon/shutdown");
            recorded.lock().expect("lock").push(line);
            if shutdown && let Some(pid) = daemon {
                let _ = Command::new("kill").arg(pid.to_string()).status();
            }
        }
    });
    Channel { port, seen }
}

fn requests(channel: &Channel) -> Vec<String> {
    // The server thread records after it answers; give it a moment.
    thread::sleep(Duration::from_millis(150));
    channel.seen.lock().expect("lock").clone()
}

fn stops(channel: &Channel) -> usize {
    requests(channel)
        .iter()
        .filter(|line| line.contains("/v1/daemon/shutdown"))
        .count()
}

fn sleeper() -> Child {
    Command::new("sleep")
        .arg("30")
        .stdout(Stdio::null())
        .spawn()
        .expect("a stand-in daemon")
}

fn alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn finish(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// What a serving daemon publishes: the token, then the record.
fn publish(dir: &Path, daemon: u32, port: u16) {
    let state = dir.join("state");
    fs::write(state.join("channel-token"), "tok\n").expect("token");
    fs::write(
        state.join("daemon.json"),
        format!(r#"{{"pid":{daemon},"role":"serve","port":{port},"shareable":true}}"#),
    )
    .expect("record");
}

fn lease_for(dir: &Path, client_pid: u32, daemon: u32) {
    let leases = dir.join("state").join("leases");
    fs::create_dir_all(&leases).expect("leases");
    fs::write(leases.join(client_pid.to_string()), format!("{daemon}\n")).expect("lease");
}

fn record(dir: &Path) -> PathBuf {
    dir.join("state").join("daemon.json")
}

/// A service whose daemon this app started: a stand-in daemon and its channel.
fn started(dir: &Path, daemon: Child, channel: &Channel) -> DaemonService {
    publish(dir, daemon.id(), channel.port);
    DaemonService::from_connection(
        Connection::Started(Spawned {
            child: daemon,
            port: channel.port,
            token: "tok".to_string(),
        }),
        dir,
    )
}

#[test]
fn a_daemon_that_is_serving_the_folder_is_attached_to_not_started() {
    let dir = folder("attach");
    let daemon = sleeper();
    let server = channel(None);
    publish(&dir, daemon.id(), server.port);
    let mut service = DaemonService::connect(&dir, &LaunchOptions::default()).expect("attached");
    assert_eq!(service.pid(), None, "it did not start this one");
    assert!(
        service
            .client()
            .get("/v1/daemon/status", Duration::from_secs(2))
            .is_ok()
    );
    let lease = dir
        .join("state")
        .join("leases")
        .join(std::process::id().to_string());
    assert_eq!(
        fs::read_to_string(&lease).expect("the lease").trim(),
        daemon.id().to_string(),
        "it holds a lease on that daemon"
    );

    service.shutdown();
    assert!(!lease.exists(), "the lease is given back");
    assert!(alive(daemon.id()), "and the daemon is left running");
    assert_eq!(stops(&server), 0, "it is not asked to stop");
    finish(daemon);
}

#[test]
fn quitting_stops_a_daemon_this_app_started_when_nobody_else_uses_it() {
    let dir = folder("quit-alone");
    let daemon = sleeper();
    let server = channel(Some(daemon.id()));
    let mut service = started(&dir, daemon, &server);
    assert!(service.pid().is_some());
    service.shutdown();
    assert_eq!(stops(&server), 1);
    assert!(!record(&dir).exists());
    assert!(
        !dir.join("state").join("daemon.json.leaving").exists(),
        "nothing is left aside once it is gone"
    );
}

#[test]
fn quitting_leaves_a_daemon_that_a_terminal_is_using() {
    let dir = folder("quit-shared");
    let daemon = sleeper();
    let pid = daemon.id();
    let terminal = sleeper();
    lease_for(&dir, terminal.id(), pid);
    let server = channel(Some(pid));
    let mut service = started(&dir, daemon, &server);
    service.shutdown();
    assert!(alive(pid), "the terminal is still using it");
    assert_eq!(stops(&server), 0, "so it is not asked to stop");
    assert!(record(&dir).exists(), "and it can still be found");
    let _ = Command::new("kill").arg(pid.to_string()).status();
    finish(terminal);
}

#[test]
fn closing_without_a_clean_quit_follows_the_same_rules() {
    let dir = folder("drop");
    let daemon = sleeper();
    let server = channel(Some(daemon.id()));
    let service = started(&dir, daemon, &server);
    drop(service);
    assert_eq!(stops(&server), 1, "a graceful stop, not a kill");

    let shared = folder("drop-shared");
    let daemon = sleeper();
    let pid = daemon.id();
    let terminal = sleeper();
    lease_for(&shared, terminal.id(), pid);
    let server = channel(Some(pid));
    let service = started(&shared, daemon, &server);
    drop(service);
    assert!(alive(pid), "a daemon another client is using survives");
    assert_eq!(stops(&server), 0);
    let _ = Command::new("kill").arg(pid.to_string()).status();
    finish(terminal);
}

#[test]
fn retrying_replaces_a_daemon_this_app_started_even_while_a_terminal_is_attached() {
    let dir = folder("replace-owned");
    let daemon = sleeper();
    let pid = daemon.id();
    let terminal = sleeper();
    lease_for(&dir, terminal.id(), pid);
    let server = channel(Some(pid));
    let mut service = started(&dir, daemon, &server);
    // It no longer answers, so it serves nobody, and a hung one would hold the
    // folder for ever if only a polite quit were allowed.
    service.replace();
    assert_eq!(stops(&server), 1, "it is asked to stop");
    assert!(!alive(pid), "and is gone, so a new one can start");
    finish(terminal);
}

#[test]
fn retrying_never_stops_a_daemon_this_app_only_attached_to() {
    let dir = folder("replace-attached");
    let daemon = sleeper();
    let server = channel(None);
    publish(&dir, daemon.id(), server.port);
    let mut service = DaemonService::connect(&dir, &LaunchOptions::default()).expect("attached");
    let lease = dir
        .join("state")
        .join("leases")
        .join(std::process::id().to_string());
    assert!(lease.exists());
    service.replace();
    assert!(!lease.exists(), "the lease is given back");
    assert!(alive(daemon.id()), "and the daemon is not touched");
    assert_eq!(stops(&server), 0);
    finish(daemon);
}

#[test]
fn the_daemon_is_started_for_the_folder_with_what_the_app_was_configured_with() {
    let dir = folder("command");
    let options = LaunchOptions {
        source: Some(PathBuf::from("/engine/zeroclaw")),
        provider: Some("openai".to_string()),
        model: Some("gpt".to_string()),
        pin_args: vec!["--version".to_string(), "1.2".to_string()],
        env: vec![("HUTCH_PRACTICE_WORKSPACE".to_string(), "/w".to_string())],
    };
    let command = command(&dir, &options);
    let args: Vec<String> = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        args,
        [
            "serve",
            "--app-data",
            &dir.display().to_string(),
            "--port",
            "0",
            "--source",
            "/engine/zeroclaw",
            "--provider",
            "openai",
            "--model",
            "gpt",
            "--version",
            "1.2",
        ]
    );
    let env: Vec<(String, Option<String>)> = command
        .get_envs()
        .map(|(name, value)| {
            (
                name.to_string_lossy().into_owned(),
                value.map(|value| value.to_string_lossy().into_owned()),
            )
        })
        .collect();
    assert!(env.contains(&(
        "HUTCH_PRACTICE_WORKSPACE".to_string(),
        Some("/w".to_string())
    )));
    assert!(
        env.contains(&(
            "HUTCH_APP_DATA".to_string(),
            Some(dir.display().to_string())
        )),
        "{env:?}"
    );
    assert!(
        !env.iter().any(|(name, _)| name == "HUTCH_CHANNEL_TOKEN"),
        "the token is the data folder's, which another client can read"
    );
}
