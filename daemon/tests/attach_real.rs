//! The client side of sharing a daemon (`hutch-attach`) against the real binary.
//!
//! The crate's own tests use stand-in daemons. These check what only the real one
//! can: that it publishes the record the crate waits for, that the lease the crate
//! writes is one its scanner accepts, and that two clients starting at once end
//! with one daemon and both attached to it.

#![cfg(unix)]

#[path = "support/mod.rs"]
mod support;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use hutch_attach::{Connection, Departure, Spawned, connect, spawn};
use support::TestDir;

/// A process this test started. It is killed when the guard drops.
struct Proc(Child);

impl Deref for Proc {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.0
    }
}

impl DerefMut for Proc {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.0
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn serve(app_data: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hutch-daemon"));
    command
        .args(["serve", "--port", "0", "--no-health", "--app-data"])
        .arg(app_data);
    command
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

/// What a client asks a daemon before it attaches.
fn answers(port: u16, token: &str) -> bool {
    TcpStream::connect(("127.0.0.1", port)).is_ok()
        && http(port, token, "GET", "/v1/daemon/status").starts_with("HTTP/1.1 200")
}

fn stop(port: u16, token: &str) {
    let _ = http(port, token, "POST", "/v1/daemon/shutdown");
}

/// A daemon that a spawned child process (and so not this test) runs for.
struct Spawn(Spawned);

impl Drop for Spawn {
    fn drop(&mut self) {
        let _ = self.0.child.kill();
        let _ = self.0.child.wait();
    }
}

fn running(child: &mut Child) -> bool {
    child.try_wait().expect("try_wait").is_none()
}

fn exits_within(child: &mut Child, seconds: u64) -> bool {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < deadline {
        if !running(child) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn a_lease_the_crate_writes_keeps_the_real_daemon_running_until_it_is_dropped() {
    let dir = TestDir::new("attach-lease");
    let app_data = dir.app_data();
    // A client that started the daemon, and will go.
    let mut starter = Proc(Command::new("sleep").arg("600").spawn().expect("sleep"));
    let mut command = serve(&app_data);
    command
        .env_remove("HUTCH_CHANNEL_TOKEN")
        .env("HUTCH_PARENT_PID", starter.id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut daemon = Proc(command.spawn().expect("start hutch-daemon"));
    let stdout = daemon.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    reader.read_line(&mut line).expect("listening");
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut reader, &mut std::io::sink());
    });

    let connection = connect(&app_data, Duration::from_secs(10), answers, || {
        panic!("started a daemon although one was serving")
    })
    .expect("attached");
    let Connection::Attached { port, token, lease } = connection else {
        panic!("expected to attach to the daemon that was serving");
    };

    starter.kill().expect("kill the starter");
    starter.wait().expect("reap the starter");
    // The daemon looks about once a second. A slow machine can only make this wait
    // prove less, never fail it: it asserts that nothing happens.
    std::thread::sleep(Duration::from_millis(3500));
    assert!(
        running(&mut daemon) && answers(port, &token),
        "the daemon stopped with its starter although this client holds a lease"
    );

    drop(lease);
    assert!(
        exits_within(&mut daemon, 30),
        "the daemon did not stop when the last client let go"
    );
}

#[test]
fn the_crate_starts_a_real_daemon_that_another_client_then_attaches_to() {
    let dir = TestDir::new("attach-spawn");
    let app_data = dir.app_data();
    let first = connect(&app_data, Duration::from_secs(30), answers, || {
        spawn(serve(&app_data), &app_data, Duration::from_secs(30))
    })
    .expect("started");
    let Connection::Started(started) = first else {
        panic!("nothing was serving, so this client should have started one");
    };
    let started = Spawn(started);
    assert!(answers(started.0.port, &started.0.token));
    assert!(
        hutch_attach::log_path(&app_data).exists(),
        "its output goes to a log, not to pipes this client must keep open"
    );

    let second = connect(&app_data, Duration::from_secs(30), answers, || {
        panic!("a second daemon was started")
    })
    .expect("attached");
    let Connection::Attached { port, .. } = second else {
        panic!("the second client should attach to the first one's daemon");
    };
    assert_eq!(port, started.0.port);
    stop(started.0.port, &started.0.token);
}

#[test]
fn two_clients_starting_at_once_end_with_one_daemon() {
    let dir = TestDir::new("attach-race");
    let app_data = dir.app_data();
    let outcomes: Vec<Connection> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..2)
            .map(|_| {
                scope.spawn(|| {
                    connect(&app_data, Duration::from_secs(30), answers, || {
                        spawn(serve(&app_data), &app_data, Duration::from_secs(30))
                    })
                    .expect("one daemon for both")
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("client"))
            .collect()
    });
    let started = outcomes
        .iter()
        .filter(|outcome| matches!(outcome, Connection::Started(_)))
        .count();
    assert_eq!(
        started, 1,
        "exactly one client wins the folder and starts the daemon"
    );
    let mut daemon = None;
    for outcome in outcomes {
        match outcome {
            Connection::Started(started) => daemon = Some(Spawn(started)),
            Connection::Attached { .. } => {}
        }
    }
    let daemon = daemon.expect("the daemon");
    assert!(answers(daemon.0.port, &daemon.0.token), "and it is serving");
    stop(daemon.0.port, &daemon.0.token);
}

#[test]
fn a_folder_held_by_a_probe_is_waited_for_and_then_reported() {
    let dir = TestDir::new("attach-held");
    let app_data = dir.app_data();
    // Something that is not a daemon holds the folder, for as long as this test says.
    let _held = hutch_daemon::instance::acquire(&app_data, hutch_daemon::instance::Role::Update)
        .expect("hold the folder");
    let started = Instant::now();
    let result = connect(&app_data, Duration::from_millis(800), answers, || {
        spawn(serve(&app_data), &app_data, Duration::from_secs(30))
    });
    let message = match result {
        Err(message) => message,
        Ok(_) => panic!("took a folder that is held"),
    };
    assert!(message.contains("update"), "the holder is named: {message}");
    assert!(started.elapsed() >= Duration::from_millis(800), "it waited");
}

/// A client that started the real daemon, ready to leave.
fn started(app_data: &Path) -> Connection {
    connect(app_data, Duration::from_secs(30), answers, || {
        spawn(serve(app_data), app_data, Duration::from_secs(30))
    })
    .expect("started")
}

#[test]
fn the_starter_leaves_the_real_daemon_and_its_record_while_another_client_is_attached() {
    let dir = TestDir::new("attach-leave-shared");
    let app_data = dir.app_data();
    let (port, token, role) = started(&app_data).into_parts();
    // Another client: a process of its own, with a lease on this daemon.
    let other = Proc(Command::new("sleep").arg("600").spawn().expect("sleep"));
    let daemon = hutch_attach::read_record(&app_data).expect("record").pid;
    let leases = app_data.join("state").join("leases");
    std::fs::create_dir_all(&leases).expect("leases");
    std::fs::write(leases.join(other.id().to_string()), format!("{daemon}\n")).expect("lease");

    let departure = role.depart(&app_data);
    assert!(matches!(departure, Departure::Left(None)), "{departure:?}");
    assert!(
        app_data.join("state").join("daemon.json").exists(),
        "the record is back for the next client"
    );
    assert!(answers(port, &token), "and the daemon is still serving");
    stop(port, &token);
}

#[test]
fn the_starter_stops_the_real_daemon_when_nobody_else_is_attached() {
    let dir = TestDir::new("attach-leave-alone");
    let app_data = dir.app_data();
    let (port, token, role) = started(&app_data).into_parts();
    let Departure::Stop {
        mut child,
        withdrawn,
    } = role.depart(&app_data)
    else {
        panic!("nobody else is attached, so the starter stops it");
    };
    assert!(
        !app_data.join("state").join("daemon.json").exists(),
        "withdrawn before the daemon is asked to stop, so nobody can attach to it now"
    );
    assert!(
        answers(port, &token),
        "it is still serving until it is asked"
    );
    stop(port, &token);
    assert!(exits_within(&mut child, 30), "the daemon did not stop");
    assert_eq!(withdrawn.finish(&mut child), None, "it is gone");
    assert!(!app_data.join("state").join("daemon.json").exists());
    assert!(!app_data.join("state").join("daemon.json.leaving").exists());
}
