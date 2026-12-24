use std::time::{Duration, Instant};

use super::starting::{SERVES, command, kill};
use super::*;

pub(super) fn started(dir: &Path) -> Spawned {
    spawn(command(dir, SERVES), dir, Duration::from_secs(10)).expect("a stand-in daemon")
}

#[test]
fn a_serving_daemon_is_attached_to_and_nothing_is_started() {
    let dir = folder("attach");
    publish(&dir, &serving(77, 4321), Some("secret"));
    let connection = connect(
        &dir,
        Duration::from_secs(5),
        |port, token| port == 4321 && token == "secret",
        || panic!("a daemon was started although one was serving"),
    )
    .expect("attached");
    let Connection::Attached { port, token, lease } = connection else {
        panic!("expected to attach");
    };
    assert_eq!((port, token.as_str()), (4321, "secret"));
    let file = dir
        .join("state")
        .join("leases")
        .join(std::process::id().to_string());
    assert_eq!(fs::read_to_string(&file).expect("lease").trim(), "77");
    drop(lease);
    assert!(!file.exists());
}

#[test]
fn a_record_nobody_answers_for_starts_a_daemon() {
    let dir = folder("stale");
    publish(&dir, &serving(77, 4321), Some("secret"));
    let connection = connect(
        &dir,
        Duration::from_secs(5),
        |_, _| false,
        || Ok(started(&dir)),
    )
    .expect("started");
    let Connection::Started(mut spawned) = connection else {
        panic!("expected to start one");
    };
    kill(&mut spawned);
}

#[test]
fn a_daemon_that_vanishes_after_the_lease_is_not_attached_to() {
    let dir = folder("vanish");
    publish(&dir, &serving(77, 4321), Some("secret"));
    // Answers when first asked, and is gone by the time the lease is taken.
    let mut answers = vec![true, false].into_iter();
    let connection = connect(
        &dir,
        Duration::from_secs(5),
        |_, _| answers.next().unwrap_or(false),
        || Ok(started(&dir)),
    )
    .expect("started");
    assert!(matches!(connection, Connection::Started(_)));
    let lease = dir
        .join("state")
        .join("leases")
        .join(std::process::id().to_string());
    assert!(
        !lease.exists(),
        "the lease for the daemon that went away was dropped"
    );
    if let Connection::Started(mut spawned) = connection {
        kill(&mut spawned);
    }
}

#[test]
fn a_daemon_whose_record_is_withdrawn_after_the_lease_is_not_attached_to() {
    let dir = folder("withdrawn");
    publish(&dir, &serving(77, 4321), Some("secret"));
    let record = dir.join("state").join("daemon.json");
    let mut asked = 0;
    let connection = connect(
        &dir,
        Duration::from_secs(5),
        |_, _| {
            // Both questions get an answer, as a daemon that is stopping does.
            asked += 1;
            if asked == 2 {
                // Its starter withdrew the record while this client took its lease.
                fs::remove_file(&record).expect("withdraw");
            }
            true
        },
        || Ok(started(&dir)),
    )
    .expect("started its own");
    assert!(
        matches!(connection, Connection::Started(_)),
        "a daemon that is being stopped is not one to attach to"
    );
    let lease = dir
        .join("state")
        .join("leases")
        .join(std::process::id().to_string());
    assert!(!lease.exists(), "the lease for it was dropped");
    if let Connection::Started(mut spawned) = connection {
        kill(&mut spawned);
    }
}

#[test]
fn two_clients_starting_together_the_loser_attaches_to_the_winner() {
    let dir = folder("race");
    let mut tries = 0;
    let connection = connect(
        &dir,
        Duration::from_secs(5),
        |_, _| true,
        || {
            tries += 1;
            // The other client's daemon takes the folder and publishes itself.
            publish(&dir, &serving(88, 4321), Some("secret"));
            Err(SpawnError::Held(
                "another daemon holds the folder".to_string(),
            ))
        },
    )
    .expect("attached");
    assert!(matches!(connection, Connection::Attached { .. }));
    assert_eq!(tries, 1);
}

#[test]
fn a_folder_that_stays_held_ends_with_the_holders_message() {
    let dir = folder("busy");
    let started = Instant::now();
    let result = connect(
        &dir,
        Duration::from_millis(500),
        |_, _| true,
        || {
            Err(SpawnError::Held(
                "`hutch-daemon update` is using the folder".to_string(),
            ))
        },
    );
    let message = result.expect_err("it never gets the folder");
    assert!(message.contains("update"), "{message}");
    assert!(started.elapsed() >= Duration::from_millis(500), "it waited");
}

#[test]
fn a_daemon_on_a_private_token_is_not_waited_for() {
    let dir = folder("private-holder");
    let started = Instant::now();
    let result = connect(
        &dir,
        Duration::from_secs(5),
        |_, _| true,
        || {
            publish(
                &dir,
                r#"{"pid":41,"role":"serve","port":4321,"shareable":false}"#,
                None,
            );
            Err(SpawnError::Held(
                "another daemon holds the folder on a token of its own".to_string(),
            ))
        },
    );
    let message = result.expect_err("nothing to attach to");
    assert!(message.contains("token of its own"), "{message}");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "it stays that way until that daemon stops, so waiting only delays the message"
    );
}

#[test]
fn a_daemon_that_is_still_starting_is_waited_for() {
    let dir = folder("still-starting");
    let mut calls = 0;
    let result = connect(
        &dir,
        Duration::from_millis(600),
        |_, _| true,
        || {
            calls += 1;
            publish(
                &dir,
                r#"{"pid":41,"role":"serve","port":null,"shareable":true}"#,
                None,
            );
            Err(SpawnError::Held("another daemon is starting".to_string()))
        },
    );
    assert!(result.is_err());
    assert!(calls > 1, "it looked again: {calls} start(s)");
}

#[test]
fn a_real_failure_is_reported_at_once() {
    let dir = folder("failure");
    let mut calls = 0;
    let result = connect(
        &dir,
        Duration::from_secs(5),
        |_, _| true,
        || {
            calls += 1;
            Err(SpawnError::Failed(
                "cannot start the daemon: no such file".to_string(),
            ))
        },
    );
    assert!(result.expect_err("failed").contains("no such file"));
    assert_eq!(calls, 1, "no retry for a failure that is not a held folder");
}
