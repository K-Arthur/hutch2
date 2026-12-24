use std::process::Command;
use std::time::{Duration, Instant};

use super::*;

/// A stand-in daemon: `body` runs in `sh` with the data folder as `$1`.
pub(super) fn command(dir: &Path, body: &str) -> Command {
    let mut command = Command::new("sh");
    command.arg("-c").arg(body).arg("sh").arg(dir);
    command
}

/// Publishes what the real daemon publishes, in its order: the token, then the
/// record that says it is listening, each put in place whole.
pub(super) const SERVES: &str = r#"
    echo tok > "$1/state/channel-token.tmp" && mv "$1/state/channel-token.tmp" "$1/state/channel-token"
    printf '{"pid":%s,"role":"serve","port":4321,"shareable":true}' $$ > "$1/state/daemon.json.tmp"
    mv "$1/state/daemon.json.tmp" "$1/state/daemon.json"
    echo "parent=$HUTCH_PARENT_PID token=${HUTCH_CHANNEL_TOKEN:-none}"
    exec sleep 30
"#;

pub(super) fn kill(spawned: &mut Spawned) {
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
fn the_end_of_what_the_daemon_said_is_kept_not_the_start() {
    let dir = folder("long-output");
    // Long start-up lines, then the line that says why it stopped.
    let failed = command(
        &dir,
        "i=0; while [ $i -lt 6 ]; do printf 'startup %s %0200d\\n' $i 0 >&2; i=$((i+1)); done; \
         echo 'Error: cannot bind port 80' >&2; exit 1",
    );
    match spawn(failed, &dir, Duration::from_secs(10)) {
        Err(SpawnError::Failed(message)) => {
            assert!(message.contains("cannot bind port 80"), "{message}");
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
