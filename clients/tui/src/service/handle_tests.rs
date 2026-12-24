use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

use super::*;
use crate::service::scratch::folder;

/// A stand-in daemon channel. It records the first line of each request, answers
/// 200, and (once it sees a shutdown request) stops `daemon` as a real one would.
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
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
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
    // The server thread records after answering; give it a moment.
    thread::sleep(std::time::Duration::from_millis(150));
    channel.seen.lock().expect("lock").clone()
}

fn handle(role: Role, dir: &Path, channel: &Channel) -> (DaemonClient, ServiceHandle) {
    let client = DaemonClient::new("127.0.0.1", channel.port, "t");
    let handle = ServiceHandle {
        role: Some(role),
        client: client.clone(),
        base_url: format!("http://127.0.0.1:{}", channel.port),
        token: "t".to_string(),
        app_data: dir.to_path_buf(),
    };
    (client, handle)
}

fn sleeper() -> std::process::Child {
    Command::new("sleep")
        .arg("30")
        .stdout(Stdio::null())
        .spawn()
        .expect("a stand-in daemon")
}

fn lease_for(dir: &Path, client_pid: u32, daemon: u32) {
    let leases = dir.join("state").join("leases");
    fs::create_dir_all(&leases).expect("leases");
    fs::write(leases.join(client_pid.to_string()), format!("{daemon}\n")).expect("lease");
}

/// The record a serving daemon publishes, so that leaving has one to set aside.
fn publish(dir: &Path, daemon: u32) {
    let state = dir.join("state");
    fs::create_dir_all(&state).expect("state");
    fs::write(
        state.join("daemon.json"),
        format!(r#"{{"pid":{daemon},"role":"serve","port":4321,"shareable":true}}"#),
    )
    .expect("record");
}

fn alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[test]
fn quitting_never_asks_a_daemon_at_an_explicit_url_to_stop() {
    let dir = folder("quit-explicit");
    let server = channel(None);
    let (client, mut handle) = handle(Role::Explicit, &dir, &server);
    assert!(handle.attached());
    handle.shutdown(&client);
    drop(handle);
    assert_eq!(requests(&server), Vec::<String>::new());
}

#[test]
fn quitting_after_attaching_gives_the_lease_back_and_asks_nothing() {
    let dir = folder("quit-leased");
    let server = channel(None);
    let daemon = sleeper();
    let lease = hutch_attach::Lease::take(&dir, daemon.id()).expect("lease");
    let file = dir
        .join("state")
        .join("leases")
        .join(std::process::id().to_string());
    let (client, mut handle) = handle(Role::Leased(lease), &dir, &server);
    assert!(handle.attached());
    handle.shutdown(&client);
    assert!(!file.exists(), "the lease is given back");
    assert!(alive(daemon.id()));
    assert_eq!(requests(&server), Vec::<String>::new());
    let mut daemon = daemon;
    let _ = daemon.kill();
    let _ = daemon.wait();
}

#[test]
fn the_starter_asks_its_daemon_to_stop_when_nobody_else_is_attached() {
    let dir = folder("quit-alone");
    let daemon = sleeper();
    publish(&dir, daemon.id());
    let server = channel(Some(daemon.id()));
    let (client, mut handle) = handle(Role::Owner(daemon), &dir, &server);
    assert!(!handle.attached());
    handle.shutdown(&client);
    assert_eq!(
        requests(&server),
        vec!["POST /v1/daemon/shutdown HTTP/1.1".to_string()]
    );
    assert!(!dir.join("state").join("daemon.json").exists());
    assert!(
        !dir.join("state").join("daemon.json.leaving").exists(),
        "nothing is left behind once the daemon is gone"
    );
}

#[test]
fn the_starter_leaves_a_daemon_that_another_client_is_using() {
    let dir = folder("quit-shared");
    let daemon = sleeper();
    let pid = daemon.id();
    let other = sleeper();
    lease_for(&dir, other.id(), pid);
    publish(&dir, pid);
    let server = channel(Some(pid));
    let (client, mut handle) = handle(Role::Owner(daemon), &dir, &server);
    handle.shutdown(&client);
    assert!(alive(pid), "another client is using it");
    assert!(
        dir.join("state").join("daemon.json").exists(),
        "and it can still be found"
    );
    assert_eq!(
        requests(&server),
        Vec::<String>::new(),
        "so it is not asked to stop"
    );
    let _ = Command::new("kill").arg(pid.to_string()).status();
    let mut other = other;
    let _ = other.kill();
    let _ = other.wait();
}

#[test]
fn dropping_the_handle_without_a_clean_quit_asks_the_daemon_to_stop_too() {
    let dir = folder("drop-alone");
    let daemon = sleeper();
    let server = channel(Some(daemon.id()));
    let (_client, handle) = handle(Role::Owner(daemon), &dir, &server);
    drop(handle);
    assert_eq!(
        requests(&server),
        vec!["POST /v1/daemon/shutdown HTTP/1.1".to_string()],
        "a graceful stop, so the engine is not left without a supervisor"
    );
}

#[test]
fn dropping_the_handle_leaves_a_daemon_that_another_client_is_using() {
    let dir = folder("drop-shared");
    let daemon = sleeper();
    let pid = daemon.id();
    let other = sleeper();
    lease_for(&dir, other.id(), pid);
    let server = channel(Some(pid));
    let (_client, handle) = handle(Role::Owner(daemon), &dir, &server);
    drop(handle);
    assert!(alive(pid));
    assert_eq!(requests(&server), Vec::<String>::new());
    let _ = Command::new("kill").arg(pid.to_string()).status();
    let mut other = other;
    let _ = other.kill();
    let _ = other.wait();
}
