//! Parent-process watchdog for daemons spawned by a client.
//!
//! A client sets `HUTCH_PARENT_PID` when it spawns `hutch-daemon serve`.
//! If the client exits without a clean shutdown request (crashed or killed),
//! the daemon asks its channel to stop so the supervisor tears down the
//! engine instead of leaving orphaned processes.

use std::thread;
use std::time::Duration;

use super::Channel;

const CHECK_INTERVAL: Duration = Duration::from_secs(1);

impl Channel {
    /// Watch the spawning client when `HUTCH_PARENT_PID` names a live parent.
    /// The daemon exits cleanly through the normal stop path when it vanishes.
    pub fn watch_parent(&self) {
        let Some(parent) = std::env::var("HUTCH_PARENT_PID")
            .ok()
            .and_then(|value| value.trim().parse::<u32>().ok())
        else {
            return;
        };
        if parent == std::process::id() || !parent_alive(parent) {
            return;
        }
        let state = std::sync::Arc::clone(&self.state);
        thread::spawn(move || {
            loop {
                if state.stop.load(std::sync::atomic::Ordering::SeqCst) {
                    return;
                }
                if !parent_alive(parent) {
                    state.request_stop();
                    return;
                }
                thread::sleep(CHECK_INTERVAL);
            }
        });
    }
}

/// A parent that was killed but not yet reaped stays in `/proc` as a zombie
/// (state `Z`), so existing there is not the same as being alive.
#[cfg(target_os = "linux")]
fn parent_alive(pid: u32) -> bool {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false;
    };
    // `pid (comm) S ...`: comm may contain spaces and parentheses, so the state
    // is the first field after the last `)`.
    let state = stat
        .rsplit(')')
        .next()
        .and_then(|rest| rest.trim().chars().next());
    !matches!(state, Some('Z' | 'X') | None)
}

#[cfg(any(target_os = "macos", target_os = "freebsd"))]
fn parent_alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "freebsd")))]
fn parent_alive(_pid: u32) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_process_is_alive() {
        assert!(parent_alive(std::process::id()));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn missing_process_is_not_alive() {
        assert!(!parent_alive(u32::MAX));
    }

    #[cfg(target_os = "linux")]
    mod zombie {
        use super::super::parent_alive;
        use std::process::Command;
        use std::time::{Duration, Instant};

        fn state_of(pid: u32) -> Option<char> {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            stat.rsplit(')').next()?.trim().chars().next()
        }

        #[test]
        fn a_zombie_parent_is_not_alive_and_a_live_process_is() {
            assert!(parent_alive(std::process::id()));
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
            assert!(!parent_alive(pid), "a zombie parent was reported alive");
            child.wait().expect("reap");
            assert!(!parent_alive(pid), "a reaped process was reported alive");
        }
    }
}
