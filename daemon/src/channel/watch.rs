//! Watchdog for daemons spawned by a client.
//!
//! A client sets `HUTCH_PARENT_PID` when it spawns `hutch-daemon serve`.
//! If the client exits without a clean shutdown request (crashed or killed),
//! the daemon asks its channel to stop so the supervisor tears down the
//! engine instead of leaving orphaned processes.
//!
//! Other clients may attach to that daemon and write a lease (see `leases`). The
//! daemon then runs for as long as the client that started it or any lease holder
//! is there, so the first client closing does not take the others' service away.
//! A daemon started without `HUTCH_PARENT_PID` is run by a person and is never
//! stopped by this.
//!
//! The daemon stops only when it can see that the parent is gone. A check that
//! cannot tell (a process list it may not read, a parent in another PID
//! namespace, a command that will not start) leaves the daemon running: ending
//! someone's engine on a guess is worse than leaving one orphan.
//!
//! `HUTCH_PARENT_PID` must name the process that spawned the daemon, as seen in
//! the daemon's own PID namespace. Both clients set it that way. A launcher that
//! starts the daemon in another namespace (a container, a sandbox wrapper) and
//! still sets it to an outside pid is outside what the check can tell apart, and
//! should leave the variable unset.

use std::thread;
use std::time::Duration;

use super::Channel;
use super::leases;

const CHECK_INTERVAL: Duration = Duration::from_secs(1);

impl Channel {
    /// Watch the spawning client when `HUTCH_PARENT_PID` names it, and any client
    /// that attached with a lease. The daemon exits cleanly through the normal
    /// stop path when the last of them vanishes, including when they were already
    /// gone before the watch began.
    pub fn watch_clients(&self) {
        let Some(parent) = std::env::var("HUTCH_PARENT_PID")
            .ok()
            .and_then(|value| value.trim().parse::<u32>().ok())
        else {
            return;
        };
        let app_data = self.state.app_data.clone();
        let own = std::process::id();
        match parent_watch(parent, own, presence_of) {
            ParentWatch::Ignore => {}
            ParentWatch::StopNow
                if !leases::wanted(&app_data, own, Presence::Gone, presence_of) =>
            {
                self.state.request_stop();
            }
            ParentWatch::StopNow | ParentWatch::Watch => {
                let state = std::sync::Arc::clone(&self.state);
                thread::spawn(move || {
                    loop {
                        if state.stop.load(std::sync::atomic::Ordering::SeqCst) {
                            return;
                        }
                        if !leases::wanted(&app_data, own, presence_of(parent), presence_of) {
                            state.request_stop();
                            return;
                        }
                        thread::sleep(CHECK_INTERVAL);
                    }
                });
            }
        }
    }
}

/// What a check could tell about a process: the parent, or a client with a lease.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Presence {
    Alive,
    /// Positively not there (no such process, or an unreaped zombie).
    Gone,
    /// The check could not say.
    Unknown,
}

#[derive(Debug, PartialEq, Eq)]
enum ParentWatch {
    /// The variable names this very process: nothing to watch.
    Ignore,
    /// The parent is already gone, so nothing will ever stop this daemon.
    StopNow,
    /// The parent is alive or cannot be checked: poll until it is seen gone.
    Watch,
}

fn parent_watch(parent: u32, own: u32, state: impl Fn(u32) -> Presence) -> ParentWatch {
    if parent == own {
        return ParentWatch::Ignore;
    }
    match state(parent) {
        Presence::Gone => ParentWatch::StopNow,
        Presence::Alive | Presence::Unknown => ParentWatch::Watch,
    }
}

/// A parent that was killed but not yet reaped stays in `/proc` as a zombie
/// (state `Z`), so existing there is not the same as being alive.
#[cfg(target_os = "linux")]
pub(super) fn presence_of(pid: u32) -> Presence {
    linux_state(
        pid,
        std::fs::read_to_string(format!("/proc/{pid}/stat")),
        own_parent_pid(),
    )
}

/// The fields after the command name in `/proc/<pid>/stat`: the state, then the
/// parent pid. The name may contain spaces and parentheses, so they start after
/// the last `)`.
#[cfg(target_os = "linux")]
fn stat_fields(text: &str) -> impl Iterator<Item = &str> {
    text.rsplit(')').next().unwrap_or("").split_whitespace()
}

/// The pid of this process's parent as `/proc` reports it.
#[cfg(target_os = "linux")]
fn own_parent_pid() -> Option<u32> {
    let text = std::fs::read_to_string("/proc/self/stat").ok()?;
    stat_fields(&text).nth(1)?.parse().ok()
}

/// Decide from the parent's `/proc` entry and this process's own parent pid.
///
/// A missing entry is not proof by itself: it also happens when the parent is in
/// another PID namespace or hidden by `hidepid`. So a missing entry means gone
/// only when this process was re-parented to a real process (`own_parent` above
/// 0). A parent that is this process's own parent has not exited, whatever
/// `/proc` shows, and an own parent of 0 means the parent is outside this
/// namespace and cannot be checked.
#[cfg(target_os = "linux")]
fn linux_state(pid: u32, stat: std::io::Result<String>, own_parent: Option<u32>) -> Presence {
    if own_parent == Some(pid) {
        return Presence::Alive;
    }
    match stat {
        Ok(text) => match stat_fields(&text)
            .next()
            .and_then(|state| state.chars().next())
        {
            Some('Z' | 'X') => Presence::Gone,
            Some(_) => Presence::Alive,
            None => Presence::Unknown,
        },
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                && own_parent.is_some_and(|parent| parent > 0) =>
        {
            Presence::Gone
        }
        Err(_) => Presence::Unknown,
    }
}

/// Ask `ps`, which any process may run, not `kill -0`: that fails for a parent it
/// may not signal as well as for one that is gone.
#[cfg(any(target_os = "macos", target_os = "freebsd"))]
pub(super) fn presence_of(pid: u32) -> Presence {
    match std::process::Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "stat="])
        .output()
    {
        Ok(output) => classify_ps(
            output.status.success(),
            &String::from_utf8_lossy(&output.stdout),
            &String::from_utf8_lossy(&output.stderr),
        ),
        Err(_) => Presence::Unknown,
    }
}

/// `ps -p <pid> -o stat=` prints the process state and exits 0 for a process
/// that exists, and prints nothing and exits non-zero when there is none. Any
/// message on stderr, or a failure that printed something, means `ps` itself
/// could not look, which is not proof of anything.
#[cfg(any(target_os = "macos", target_os = "freebsd", test))]
fn classify_ps(success: bool, stdout: &str, stderr: &str) -> Presence {
    if !stderr.trim().is_empty() {
        return Presence::Unknown;
    }
    match (success, stdout.trim().chars().next()) {
        (true, Some('Z' | 'X')) => Presence::Gone,
        (true, Some(_)) => Presence::Alive,
        (false, None) => Presence::Gone,
        _ => Presence::Unknown,
    }
}

/// Ask `tasklist`, which ships with every Windows, for exactly this pid.
#[cfg(target_os = "windows")]
pub(super) fn presence_of(pid: u32) -> Presence {
    match std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
    {
        Ok(output) => classify_tasklist(
            pid,
            output.status.success(),
            &String::from_utf8_lossy(&output.stdout),
        ),
        Err(_) => Presence::Unknown,
    }
}

/// `tasklist /FI "PID eq <pid>" /FO CSV /NH` prints one quoted CSV row per
/// match (`"name.exe","<pid>",...`) and, when nothing matches, a localised
/// informational line and exit 0. So a row whose second field is the pid means
/// alive, a successful run with no such row means gone, and anything else
/// (a failed run, empty output) proves nothing.
#[cfg(any(target_os = "windows", test))]
fn classify_tasklist(pid: u32, success: bool, stdout: &str) -> Presence {
    if !success || stdout.trim().is_empty() {
        return Presence::Unknown;
    }
    let wanted = pid.to_string();
    let listed = stdout.lines().any(|line| {
        line.split("\",\"")
            .nth(1)
            .is_some_and(|field| field.trim_matches('"') == wanted)
    });
    if listed {
        Presence::Alive
    } else {
        Presence::Gone
    }
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    target_os = "windows"
)))]
pub(super) fn presence_of(_pid: u32) -> Presence {
    Presence::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_parent_seen_gone_stops_the_daemon_at_start() {
        assert_eq!(
            parent_watch(10, 20, |_| Presence::Gone),
            ParentWatch::StopNow
        );
        assert_eq!(
            parent_watch(10, 20, |_| Presence::Alive),
            ParentWatch::Watch
        );
        assert_eq!(
            parent_watch(10, 20, |_| Presence::Unknown),
            ParentWatch::Watch,
            "a check that cannot tell must not end the daemon"
        );
        assert_eq!(
            parent_watch(20, 20, |_| Presence::Gone),
            ParentWatch::Ignore,
            "the variable naming this very process is ignored"
        );
    }

    #[test]
    fn what_ps_says_is_read_with_care() {
        assert_eq!(classify_ps(true, "Ss\n", ""), Presence::Alive);
        assert_eq!(classify_ps(true, "R+\n", ""), Presence::Alive);
        assert_eq!(classify_ps(true, "Z\n", ""), Presence::Gone, "a zombie");
        assert_eq!(
            classify_ps(false, "", ""),
            Presence::Gone,
            "no output and a failure is how ps says there is no such process"
        );
        assert_eq!(
            classify_ps(false, "", "ps: Operation not permitted\n"),
            Presence::Unknown,
            "ps that could not look is not proof the parent is gone"
        );
        assert_eq!(classify_ps(false, "Ss\n", ""), Presence::Unknown);
        assert_eq!(classify_ps(true, "", ""), Presence::Unknown);
    }

    #[test]
    fn tasklist_rows_decide_presence_on_windows() {
        let row = "\"hutch-desktop.exe\",\"4120\",\"Console\",\"1\",\"52,140 K\"\r\n";
        assert_eq!(classify_tasklist(4120, true, row), Presence::Alive);
        assert_eq!(
            classify_tasklist(412, true, row),
            Presence::Gone,
            "a pid that only appears inside another pid is not a match"
        );
        let none = "INFO: No tasks are running which match the specified criteria.\r\n";
        assert_eq!(classify_tasklist(4120, true, none), Presence::Gone);
        let german = "INFORMATION: Es werden keine Aufgaben mit den angegebenen Kriterien ausgef\u{fc}hrt.\r\n";
        assert_eq!(classify_tasklist(4120, true, german), Presence::Gone);
        assert_eq!(classify_tasklist(4120, false, row), Presence::Unknown);
        assert_eq!(classify_tasklist(4120, true, "  "), Presence::Unknown);
    }

    #[test]
    fn current_process_is_alive() {
        assert_eq!(presence_of(std::process::id()), Presence::Alive);
    }

    #[cfg(target_os = "linux")]
    mod linux {
        use super::super::{Presence, linux_state, own_parent_pid, presence_of, stat_fields};
        use std::io::{Error, ErrorKind};
        use std::process::Command;
        use std::time::{Duration, Instant};

        fn ok(text: &str) -> std::io::Result<String> {
            Ok(text.to_string())
        }

        fn missing() -> std::io::Result<String> {
            Err(Error::from(ErrorKind::NotFound))
        }

        #[test]
        fn what_the_process_list_says_is_read_with_care() {
            assert_eq!(
                linux_state(12, ok("12 (sh) S 1 12"), Some(1)),
                Presence::Alive
            );
            assert_eq!(
                linux_state(12, ok("12 (sh) Z 1 12"), Some(1)),
                Presence::Gone
            );
            assert_eq!(
                linux_state(12, ok("12 (sh) X 1 12"), Some(1)),
                Presence::Gone
            );
            assert_eq!(
                linux_state(12, ok("12 (a) b) R 1 12"), Some(1)),
                Presence::Alive,
                "a ')' inside the command name must not hide the state"
            );
            assert_eq!(linux_state(12, ok(""), Some(1)), Presence::Unknown);
            assert_eq!(
                linux_state(12, Err(Error::from(ErrorKind::PermissionDenied)), Some(1)),
                Presence::Unknown,
                "a process list that cannot be read is not proof the parent is gone"
            );
        }

        #[test]
        fn a_missing_entry_means_gone_only_when_this_process_was_re_parented() {
            assert_eq!(
                linux_state(12, missing(), Some(1)),
                Presence::Gone,
                "re-parented to a real process, and the parent is not there"
            );
            assert_eq!(
                linux_state(12, missing(), Some(0)),
                Presence::Unknown,
                "a parent pid of 0 means the parent is in another PID namespace"
            );
            assert_eq!(linux_state(12, missing(), None), Presence::Unknown);
            assert_eq!(
                linux_state(12, missing(), Some(12)),
                Presence::Alive,
                "the parent is this process's own parent, so it has not exited"
            );
        }

        #[test]
        fn the_parent_pid_is_read_after_the_command_name() {
            let fields: Vec<&str> = stat_fields("12 (a) b) R 345 12 12").collect();
            assert_eq!(&fields[..2], ["R", "345"]);
            // 0 is a valid answer (a test runner that is itself the namespace's
            // init), so only that it can be read at all.
            assert!(own_parent_pid().is_some());
        }

        fn state_of(pid: u32) -> Option<char> {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            stat.rsplit(')').next()?.trim().chars().next()
        }

        #[test]
        fn a_zombie_parent_is_gone_and_a_live_process_is_alive() {
            assert_eq!(presence_of(std::process::id()), Presence::Alive);
            // A child that exited but was not waited for stays in /proc as a zombie.
            let mut child = Command::new("sh")
                .args(["-c", "exit 0"])
                .spawn()
                .expect("sh");
            let pid = child.id();
            let deadline = Instant::now() + Duration::from_secs(5);
            while state_of(pid) != Some('Z') {
                assert!(Instant::now() < deadline, "the child never became a zombie");
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(presence_of(pid), Presence::Gone, "a zombie parent");
            child.wait().expect("reap");
            // Not presence_of: with a parent pid of 0 (a test runner that is a
            // namespace's init) a missing entry is rightly "cannot tell".
            assert_eq!(
                linux_state(
                    pid,
                    std::fs::read_to_string(format!("/proc/{pid}/stat")),
                    Some(1)
                ),
                Presence::Gone,
                "a reaped process"
            );
        }
    }
}
