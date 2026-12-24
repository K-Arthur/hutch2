use std::process::Child;
use std::thread;
use std::time::{Duration, Instant};

/// Wait for `child` to exit until `deadline`, then kill it. The deadline is the
/// whole budget for a shutdown, started before the request that asks for it, so
/// a slow answer leaves less time to wait and never adds to it. Whatever the
/// deadline says, the child gets at least `floor` from now, so one that answered
/// late is not killed in the middle of a shutdown that was about to finish.
pub(super) fn wait_or_kill(child: &mut Child, deadline: Instant, floor: Duration) {
    let deadline = deadline.max(Instant::now() + floor);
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
        wait_or_kill(
            &mut child,
            started + Duration::from_secs(10),
            Duration::ZERO,
        );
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
        wait_or_kill(
            &mut child,
            started + Duration::from_millis(300),
            Duration::ZERO,
        );
        let waited = started.elapsed();
        assert!(waited >= Duration::from_millis(300), "{waited:?}");
        assert!(waited < Duration::from_secs(3), "{waited:?}");
        assert!(
            child.try_wait().expect("try_wait").is_some(),
            "still running"
        );
    }

    #[test]
    fn a_late_answer_still_leaves_the_child_time_to_exit() {
        let mut child = Command::new("sh")
            .args(["-c", "sleep 0.2"])
            .spawn()
            .expect("sh");
        let started = Instant::now();
        // The deadline is already past, as when the request used the whole budget.
        wait_or_kill(&mut child, started, Duration::from_secs(5));
        let status = child.try_wait().expect("try_wait").expect("it exited");
        assert!(status.success(), "it was killed before it could exit");
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
    }
}
