use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::*;
use crate::service::scratch::folder;

fn options(binary: &str) -> Options {
    Options {
        url: None,
        token: None,
        binary: PathBuf::from(binary),
        held_for: Duration::from_millis(300),
        start_within: Duration::from_secs(10),
    }
}

fn explicit_options(url: &str, token: Option<&str>) -> Options {
    Options {
        url: Some(url.to_string()),
        token: token.map(str::to_string),
        ..options("hutch-daemon-that-must-not-run")
    }
}

#[test]
fn an_explicit_url_uses_the_token_from_the_environment() {
    let dir = folder("explicit-env");
    fs::write(dir.join("state").join("channel-token"), "from-the-file\n").expect("token");
    let found = connect_with(
        &dir,
        &explicit_options("http://127.0.0.1:4321", Some("from-env")),
        |_| {},
    )
    .expect("connected");
    assert_eq!(found.token, "from-env", "the environment wins");
    assert_eq!(found.base_url, "http://127.0.0.1:4321");
    assert!(matches!(found.role, Role::Explicit));
}

#[test]
fn an_explicit_url_reads_the_data_folders_token_file_when_the_environment_has_none() {
    let dir = folder("explicit-file");
    fs::write(dir.join("state").join("channel-token"), "from-the-file\n").expect("token");
    let found = connect_with(
        &dir,
        &explicit_options("http://127.0.0.1:4321", None),
        |_| {},
    )
    .expect("connected");
    assert_eq!(found.token, "from-the-file");
}

#[test]
fn an_explicit_url_with_no_token_anywhere_says_how_to_give_one() {
    let dir = folder("explicit-none");
    let Err(problem) = connect_with(
        &dir,
        &explicit_options("http://127.0.0.1:4321", None),
        |_| {},
    ) else {
        panic!("a daemon cannot be used without its token");
    };
    assert_eq!(problem.code, "no_channel_token");
    assert!(
        problem.message.contains("HUTCH_CHANNEL_TOKEN"),
        "{}",
        problem.message
    );
    assert!(
        problem.message.contains("channel-token"),
        "{}",
        problem.message
    );
}

#[test]
fn an_explicit_url_that_is_not_a_url_is_reported() {
    let dir = folder("explicit-bad");
    let Err(problem) = connect_with(&dir, &explicit_options("not a url", Some("t")), |_| {}) else {
        panic!("expected a problem");
    };
    assert_eq!(problem.code, "bad_daemon_url");
}

/// A stand-in `hutch-daemon serve --app-data <dir> ...`: publishes what the real one
/// does, then waits.
#[cfg(unix)]
fn stand_in(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("hutch-daemon");
    fs::write(
        &script,
        r#"#!/bin/sh
while [ "$#" -gt 0 ]; do
  if [ "$1" = "--app-data" ]; then app="$2"; fi
  shift
done
echo tok > "$app/state/channel-token.tmp" && mv "$app/state/channel-token.tmp" "$app/state/channel-token"
printf '{"pid":%s,"role":"serve","port":4321,"shareable":true}' $$ > "$app/state/daemon.json.tmp"
mv "$app/state/daemon.json.tmp" "$app/state/daemon.json"
exec sleep 30
"#,
    )
    .expect("script");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod");
    script
}

#[cfg(unix)]
fn serving(dir: &Path, pid: u32, port: u16) {
    fs::write(dir.join("state").join("channel-token"), "tok\n").expect("token");
    fs::write(
        dir.join("state").join("daemon.json"),
        format!(r#"{{"pid":{pid},"role":"serve","port":{port},"shareable":true}}"#),
    )
    .expect("record");
}

/// A port that nothing is listening on.
#[cfg(unix)]
fn closed_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.local_addr().expect("address").port()
}

#[cfg(unix)]
#[test]
fn with_nothing_serving_it_starts_a_daemon_for_others_to_attach_to() {
    let dir = folder("start");
    let script = stand_in(&dir);
    let found =
        connect_with(&dir, &options(script.to_str().expect("path")), |_| {}).expect("started");
    assert_eq!(
        (found.token.as_str(), found.base_url.as_str()),
        ("tok", "http://127.0.0.1:4321")
    );
    let Role::Owner(mut child) = found.role else {
        panic!("it started the daemon, so it owns it");
    };
    assert!(
        dir.join("logs").join("daemon.log").exists(),
        "the daemon's output goes to a log, not to this app's pipes"
    );
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(unix)]
#[test]
fn a_daemon_that_is_not_answering_is_not_attached_to() {
    // A record for a daemon that is gone: nothing answers on its port.
    let dir = folder("stale");
    serving(&dir, 1, closed_port());
    let script = stand_in(&dir);
    let found =
        connect_with(&dir, &options(script.to_str().expect("path")), |_| {}).expect("started");
    assert!(matches!(found.role, Role::Owner(_)), "it started its own");
    if let Role::Owner(mut child) = found.role {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(unix)]
#[test]
fn a_daemon_that_fails_to_start_says_why_even_after_output_that_is_not_text() {
    use std::os::unix::fs::PermissionsExt;
    let dir = folder("fails");
    let script = dir.join("hutch-daemon");
    fs::write(
        &script,
        "#!/bin/sh\nprintf '\\377\\376 not text\\n' >&2\necho 'cannot read the router config' >&2\nexit 1\n",
    )
    .expect("script");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod");
    let Err(problem) = connect_with(&dir, &options(script.to_str().expect("path")), |_| {}) else {
        panic!("a daemon that exits is not a connection");
    };
    assert_eq!(problem.code, "spawn_failed");
    assert!(
        problem.message.contains("cannot read the router config"),
        "{}",
        problem.message
    );
}

#[test]
fn a_daemon_that_is_not_there_is_named_in_the_message() {
    let dir = folder("missing");
    let Err(problem) = connect_with(&dir, &options("/no/such/place/hutch-daemon"), |_| {}) else {
        panic!("there is nothing to start");
    };
    assert!(
        problem.message.contains("/no/such/place/hutch-daemon"),
        "{}",
        problem.message
    );
}

#[test]
fn a_variable_that_is_set_to_nothing_is_not_set() {
    assert_eq!(present(None), None);
    assert_eq!(present(Some(String::new())), None, "HUTCH_DAEMON_URL=");
    assert_eq!(present(Some("  \n".to_string())), None);
    assert_eq!(
        present(Some(" tok \n".to_string())),
        Some("tok".to_string())
    );
}
