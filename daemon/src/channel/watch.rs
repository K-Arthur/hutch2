//! Parent-process watchdog for daemons spawned by a client.
//!
//! A client sets `HUTCH_PARENT_PID` when it spawns `hutch-daemon serve`.
//! If the client exits without a clean shutdown request (crashed or killed),
//! the daemon asks its channel to stop so the supervisor tears down the
//! engine instead of leaving orphaned processes.

use std::path::Path;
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

#[cfg(target_os = "linux")]
fn parent_alive(pid: u32) -> bool {
    Path::new("/proc").join(pid.to_string()).exists()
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
}
