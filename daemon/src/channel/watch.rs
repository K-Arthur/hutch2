//! Parent-process watchdog for daemons spawned by a client.
//!
//! A client sets `HUTCH_PARENT_PID` when it spawns `hutch-daemon serve`.
//! If the client exits without a clean shutdown request (crashed or killed),
//! the daemon asks its channel to stop so the supervisor tears down the
//! engine instead of leaving orphaned processes.
//!
//! The daemon stops only when it can see that the parent is gone. A check that
//! cannot tell (a process list it may not read, a command that will not start)
//! leaves the daemon running: ending someone's engine on a guess is worse than
//! leaving one orphan.

use std::thread;
use std::time::Duration;

use super::Channel;

const CHECK_INTERVAL: Duration = Duration::from_secs(1);

impl Channel {
    /// Watch the spawning client when `HUTCH_PARENT_PID` names it. The daemon
    /// exits cleanly through the normal stop path when it vanishes, including
    /// when it was already gone before the watch began.
    pub fn watch_parent(&self) {
        let Some(parent) = std::env::var("HUTCH_PARENT_PID")
            .ok()
            .and_then(|value| value.trim().parse::<u32>().ok())
        else {
            return;
        };
        match parent_watch(parent, std::process::id(), parent_state) {
            ParentWatch::Ignore => {}
            ParentWatch::StopNow => self.state.request_stop(),
            ParentWatch::Watch => {
                let state = std::sync::Arc::clone(&self.state);
                thread::spawn(move || {
                    loop {
                        if state.stop.load(std::sync::atomic::Ordering::SeqCst) {
                            return;
                        }
                        if parent_state(parent) == Parent::Gone {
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

/// What a check could tell about the parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Parent {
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

fn parent_watch(parent: u32, own: u32, state: impl Fn(u32) -> Parent) -> ParentWatch {
    if parent == own {
        return ParentWatch::Ignore;
    }
    match state(parent) {
        Parent::Gone => ParentWatch::StopNow,
        Parent::Alive | Parent::Unknown => ParentWatch::Watch,
    }
}

/// A parent that was killed but not yet reaped stays in `/proc` as a zombie
/// (state `Z`), so existing there is not the same as being alive.
#[cfg(target_os = "linux")]
fn parent_state(pid: u32) -> Parent {
    linux_state(std::fs::read_to_string(format!("/proc/{pid}/stat")))
}

/// `pid (comm) S ...`: comm may contain spaces and parentheses, so the state is
/// the first field after the last `)`. Only "no such file" means gone: any other
/// read error (a hidden process list, a different PID namespace) is not proof.
#[cfg(target_os = "linux")]
fn linux_state(stat: std::io::Result<String>) -> Parent {
    match stat {
        Ok(stat) => match stat
            .rsplit(')')
            .next()
            .and_then(|rest| rest.trim().chars().next())
        {
            Some('Z' | 'X') => Parent::Gone,
            Some(_) => Parent::Alive,
            None => Parent::Unknown,
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Parent::Gone,
        Err(_) => Parent::Unknown,
    }
}

#[cfg(any(target_os = "macos", target_os = "freebsd"))]
fn parent_state(pid: u32) -> Parent {
    match std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .status()
    {
        Ok(status) if status.success() => Parent::Alive,
        Ok(_) => Parent::Gone,
        Err(_) => Parent::Unknown,
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "freebsd")))]
fn parent_state(_pid: u32) -> Parent {
    Parent::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_parent_seen_gone_stops_the_daemon_at_start() {
        assert_eq!(parent_watch(10, 20, |_| Parent::Gone), ParentWatch::StopNow);
        assert_eq!(parent_watch(10, 20, |_| Parent::Alive), ParentWatch::Watch);
        assert_eq!(
            parent_watch(10, 20, |_| Parent::Unknown),
            ParentWatch::Watch,
            "a check that cannot tell must not end the daemon"
        );
        assert_eq!(
            parent_watch(20, 20, |_| Parent::Gone),
            ParentWatch::Ignore,
            "the variable naming this very process is ignored"
        );
    }

    #[test]
    fn current_process_is_alive() {
        assert_eq!(parent_state(std::process::id()), Parent::Alive);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn missing_process_is_gone() {
        assert_eq!(parent_state(u32::MAX), Parent::Gone);
    }

    #[cfg(target_os = "linux")]
    mod linux {
        use super::super::{Parent, linux_state, parent_state};
        use std::io::{Error, ErrorKind};
        use std::process::Command;
        use std::time::{Duration, Instant};

        fn ok(text: &str) -> std::io::Result<String> {
            Ok(text.to_string())
        }

        #[test]
        fn what_the_process_list_says_is_read_with_care() {
            assert_eq!(linux_state(ok("12 (sh) S 1 12")), Parent::Alive);
            assert_eq!(linux_state(ok("12 (sh) Z 1 12")), Parent::Gone);
            assert_eq!(linux_state(ok("12 (sh) X 1 12")), Parent::Gone);
            assert_eq!(
                linux_state(ok("12 (a) b) R 1 12")),
                Parent::Alive,
                "a ')' inside the command name must not hide the state"
            );
            assert_eq!(linux_state(ok("")), Parent::Unknown);
            assert_eq!(
                linux_state(Err(Error::from(ErrorKind::NotFound))),
                Parent::Gone
            );
            assert_eq!(
                linux_state(Err(Error::from(ErrorKind::PermissionDenied))),
                Parent::Unknown,
                "a process list that cannot be read is not proof the parent is gone"
            );
        }

        fn state_of(pid: u32) -> Option<char> {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            stat.rsplit(')').next()?.trim().chars().next()
        }

        #[test]
        fn a_zombie_parent_is_gone_and_a_live_process_is_alive() {
            assert_eq!(parent_state(std::process::id()), Parent::Alive);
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
            assert_eq!(parent_state(pid), Parent::Gone, "a zombie parent");
            child.wait().expect("reap");
            assert_eq!(parent_state(pid), Parent::Gone, "a reaped process");
        }
    }
}
