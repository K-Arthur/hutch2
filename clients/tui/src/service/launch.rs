use std::io::{self, BufRead, BufReader, Read};
use std::process::{Child, ChildStderr};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::model::Problem;

const LISTENING_TIMEOUT: Duration = Duration::from_secs(30);

pub(super) fn read_listening_port(child: &mut Child) -> Result<u16, Problem> {
    let Some(stdout) = child.stdout.take() else {
        return Err(Problem::new(
            0,
            "spawn_failed",
            "the daemon service has no stdout",
        ));
    };
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        let result = reader.read_line(&mut line).map(|_| line);
        let _ = sender.send(result);
    });
    let line = match receiver.recv_timeout(LISTENING_TIMEOUT) {
        Ok(Ok(line)) => line,
        Ok(Err(error)) => {
            return Err(Problem::new(
                0,
                "spawn_failed",
                format!("cannot read the daemon handshake: {error}"),
            ));
        }
        Err(_) => {
            return Err(Problem::new(
                0,
                "spawn_failed",
                "the daemon service did not start in time",
            ));
        }
    };
    let value: Value = serde_json::from_str(line.trim())
        .map_err(|error| Problem::new(0, "spawn_failed", format!("no listening line: {error}")))?;
    if value.get("event").and_then(Value::as_str) != Some("listening") {
        return Err(Problem::new(
            0,
            "spawn_failed",
            format!("unexpected handshake: {}", line.trim()),
        ));
    }
    let port = value
        .get("port")
        .and_then(Value::as_u64)
        .and_then(|port| u16::try_from(port).ok())
        .ok_or_else(|| Problem::new(0, "spawn_failed", "the daemon service reported no port"))?;
    Ok(port)
}

pub(super) fn read_stderr(child: &mut Child) -> String {
    let Some(stderr) = child.stderr.take() else {
        return String::new();
    };
    // Bytes, not text: one byte that is not UTF-8 must not discard the whole
    // message.
    let mut bytes = Vec::new();
    let _ = BufReader::new(stderr).read_to_end(&mut bytes);
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    lines
        .iter()
        .rev()
        .take(8)
        .rev()
        .copied()
        .collect::<Vec<_>>()
        .join("; ")
        .chars()
        .take(1000)
        .collect()
}

/// Keep reading the engine's stderr until it closes. If nobody reads, the pipe
/// fills and the engine blocks; if the read end is dropped, the engine's next
/// `eprintln!` fails and panics. Bytes, not lines: output that is not valid
/// UTF-8 must not end the loop.
pub(super) fn drain(stderr: ChildStderr) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut stderr = stderr;
        let _ = io::copy(&mut stderr, &mut io::sink());
    })
}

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
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[test]
    fn invalid_utf8_on_stderr_does_not_close_the_pipe() {
        let mut child = Command::new("sh")
            .arg("-c")
            .arg("printf 'bad\\377line\\n' >&2; head -c 300000 /dev/zero | tr '\\0' 'x' >&2; echo done >&2")
            .stderr(Stdio::piped())
            .spawn()
            .expect("sh");
        let reader = drain(child.stderr.take().expect("stderr"));
        let status = child.wait().expect("wait");
        reader.join().expect("drain thread");
        assert!(
            status.success(),
            "the child was killed writing to stderr: {status:?}"
        );
    }

    #[test]
    fn a_start_failure_message_survives_invalid_utf8_before_it() {
        let mut child = Command::new("sh")
            .arg("-c")
            .arg("printf 'bad\\377byte\\nengine start failed: no such file\\n' >&2; exit 1")
            .stderr(Stdio::piped())
            .spawn()
            .expect("sh");
        let detail = read_stderr(&mut child);
        child.wait().expect("wait");
        assert!(
            detail.contains("engine start failed: no such file"),
            "{detail:?}"
        );
    }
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
