use std::process::Child;
use std::thread;
use std::time::{Duration, Instant};

/// Wait for `child` to exit until `deadline`, then kill it. The deadline is the
/// whole budget for a shutdown, started before the request that asks for it, so
/// a slow answer leaves less time to wait and never adds to it.
pub(super) fn wait_or_kill(child: &mut Child, deadline: Instant) {
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(all(test, unix))]
mod wait_tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn a_child_that_exits_is_not_waited_out() {
        let mut child = Command::new("sh")
            .args(["-c", "exit 0"])
            .spawn()
            .expect("sh");
        let started = Instant::now();
        wait_or_kill(&mut child, started + Duration::from_secs(10));
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_child_that_will_not_exit_is_killed_at_the_deadline() {
        let mut child = Command::new("sleep").arg("30").spawn().expect("sleep");
        let started = Instant::now();
        wait_or_kill(&mut child, started + Duration::from_millis(300));
        let waited = started.elapsed();
        assert!(waited >= Duration::from_millis(300), "{waited:?}");
        assert!(waited < Duration::from_secs(3), "{waited:?}");
        assert!(
            child.try_wait().expect("try_wait").is_some(),
            "still running"
        );
    }
}
