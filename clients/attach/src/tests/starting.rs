use std::process::Command;
use std::time::{Duration, Instant};

use super::*;

/// A stand-in daemon: `body` runs in `sh` with the data folder as `$1`.
fn command(dir: &Path, body: &str) -> Command {
    let mut command = Command::new("sh");
    command.arg("-c").arg(body).arg("sh").arg(dir);
    command
}

/// Publishes what the real daemon publishes, in its order: the token, then the
/// record that says it is listening, each put in place whole.
const SERVES: &str = r#"
    echo tok > "$1/state/channel-token.tmp" && mv "$1/state/channel-token.tmp" "$1/state/channel-token"
    printf '{"pid":%s,"role":"serve","port":4321,"shareable":true}' $$ > "$1/state/daemon.json.tmp"
    mv "$1/state/daemon.json.tmp" "$1/state/daemon.json"
    echo "parent=$HUTCH_PARENT_PID token=${HUTCH_CHANNEL_TOKEN:-none}"
    exec sleep 30
"#;

fn kill(spawned: &mut Spawned) {
    let _ = spawned.child.kill();
    let _ = spawned.child.wait();
}

#[test]
fn it_waits_for_the_record_of_the_daemon_it_started() {
    let dir = folder("spawn");
    let mut shared = command(&dir, SERVES);
    shared.env("HUTCH_CHANNEL_TOKEN", "private");
    let mut spawned = spawn(shared, &dir, Duration::from_secs(10)).expect("ready");
    assert_eq!((spawned.port, spawned.token.as_str()), (4321, "tok"));
    let log = fs::read_to_string(log_path(&dir)).expect("the log");
    assert!(
        log.contains(&format!("parent={}", std::process::id())),
        "it runs for this process: {log}"
    );
    assert!(
        log.contains("token=none"),
        "a token in the environment would make it unshareable: {log}"
    );
    kill(&mut spawned);
}

#[cfg(target_os = "linux")]
#[test]
fn it_runs_in_a_process_group_of_its_own() {
    let dir = folder("group");
    let mut spawned = spawn(command(&dir, SERVES), &dir, Duration::from_secs(10)).expect("ready");
    let stat = fs::read_to_string(format!("/proc/{}/stat", spawned.child.id())).expect("stat");
    let group: u32 = stat
        .rsplit(')')
        .next()
        .and_then(|rest| rest.split_whitespace().nth(2))
        .and_then(|field| field.parse().ok())
        .expect("the process group");
    assert_eq!(
        group,
        spawned.child.id(),
        "a closed terminal must not reach it"
    );
    kill(&mut spawned);
}

#[test]
fn a_folder_held_by_another_command_is_held_and_not_a_failure() {
    let dir = folder("held");
    let held = command(
        &dir,
        "echo 'another daemon is already serving' >&2; exit 75",
    );
    match spawn(held, &dir, Duration::from_secs(10)) {
        Err(SpawnError::Held(message)) => {
            assert!(message.contains("already serving"), "{message}");
        }
        other => panic!("expected Held, got {other:?}"),
    }
}

#[test]
fn any_other_exit_is_a_failure_with_what_the_daemon_said() {
    let dir = folder("failed");
    let failed = command(&dir, "echo 'cannot read the config' >&2; exit 1");
    match spawn(failed, &dir, Duration::from_secs(10)) {
        Err(SpawnError::Failed(message)) => {
            assert!(message.contains("cannot read the config"), "{message}");
        }
        other => panic!("expected Failed, got {other:?}"),
    }
}

#[test]
fn a_record_from_an_earlier_daemon_is_not_this_one() {
    let dir = folder("stale-record");
    publish(&dir, &serving(1, 9999), Some("old"));
    let started = Instant::now();
    let result = spawn(
        command(&dir, "exec sleep 30"),
        &dir,
        Duration::from_millis(400),
    );
    assert!(
        matches!(&result, Err(SpawnError::Failed(message)) if message.contains("in time")),
        "{result:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "it gave up and stopped the child"
    );
}

#[test]
fn a_daemon_that_does_not_use_the_shared_token_is_refused() {
    let dir = folder("private");
    let private = command(
        &dir,
        r#"printf '{"pid":%s,"role":"serve","port":4321,"shareable":false}' $$ > "$1/state/daemon.json"; exec sleep 30"#,
    );
    let result = spawn(private, &dir, Duration::from_secs(10));
    assert!(
        matches!(&result, Err(SpawnError::Failed(message)) if message.contains("shared token")),
        "{result:?}"
    );
}

/// Whether the process `pid` is still there.
fn alive(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[test]
fn a_daemon_that_is_refused_is_not_left_running() {
    let dir = folder("refused");
    let private = command(
        &dir,
        r#"echo $$ > "$1/pid"
           printf '{"pid":%s,"role":"serve","port":4321,"shareable":false}' $$ > "$1/state/daemon.json"
           exec sleep 30"#,
    );
    assert!(spawn(private, &dir, Duration::from_secs(10)).is_err());
    let pid = fs::read_to_string(dir.join("pid")).expect("its pid");
    assert!(
        !alive(pid.trim()),
        "it would hold the folder and nobody could attach"
    );
}

#[test]
fn a_start_that_loses_the_folder_leaves_the_running_daemons_log_alone() {
    let dir = folder("log-held");
    let log = log_path(&dir);
    fs::create_dir_all(log.parent().expect("a folder")).expect("logs");
    fs::write(&log, "output of the daemon that is running\n").expect("its log");
    let held = command(
        &dir,
        "echo 'another daemon is already serving' >&2; exit 75",
    );
    let Err(SpawnError::Held(message)) = spawn(held, &dir, Duration::from_secs(10)) else {
        panic!("expected Held");
    };
    assert!(message.contains("already serving"), "{message}");
    assert!(
        !message.contains("running"),
        "the message is about this start, not the other daemon: {message}"
    );
    assert_eq!(
        fs::read_to_string(&log).expect("its log"),
        "output of the daemon that is running\n",
        "a daemon that is running still writes to this file"
    );
    let names: Vec<_> = fs::read_dir(log.parent().expect("a folder"))
        .expect("logs")
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(names.len(), 1, "nothing is left behind: {names:?}");
}

#[test]
fn a_started_daemon_owns_the_log_from_its_first_line() {
    let dir = folder("log-owned");
    let log = log_path(&dir);
    fs::create_dir_all(log.parent().expect("a folder")).expect("logs");
    fs::write(&log, "output of an earlier run\n").expect("an earlier log");
    let mut spawned = spawn(command(&dir, SERVES), &dir, Duration::from_secs(10)).expect("ready");
    let text = fs::read_to_string(&log).expect("the log");
    assert!(text.contains("parent="), "{text}");
    assert!(!text.contains("earlier run"), "{text}");
    let names = fs::read_dir(log.parent().expect("a folder"))
        .expect("logs")
        .count();
    assert_eq!(names, 1, "only the log");
    kill(&mut spawned);
}

#[test]
fn a_failed_start_leaves_its_output_in_the_log_for_the_person_to_read() {
    let dir = folder("log-failed");
    let failed = command(&dir, "echo 'cannot read the config' >&2; exit 1");
    assert!(spawn(failed, &dir, Duration::from_secs(10)).is_err());
    let text = fs::read_to_string(log_path(&dir)).expect("the log");
    assert!(text.contains("cannot read the config"), "{text}");
}

fn started(dir: &Path) -> Spawned {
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
fn a_daemon_that_cannot_be_started_is_named() {
    let dir = folder("no-binary");
    let missing = Command::new("/no/such/place/hutch-daemon");
    match spawn(missing, &dir, Duration::from_secs(10)) {
        Err(SpawnError::Failed(message)) => {
            assert!(message.contains("/no/such/place/hutch-daemon"), "{message}");
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    let logs = fs::read_dir(dir.join("logs")).expect("logs").count();
    assert_eq!(logs, 0, "no scratch file left for a start that never began");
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
