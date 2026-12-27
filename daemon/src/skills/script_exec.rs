//! Running one skill script: a cleared environment (only the pass-through
//! names a program needs, plus `HUTCH_SKILL_*` and `HUTCH_WORKSPACE`), a time
//! limit after which the process is killed, and a cap on the output kept.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const TIMEOUT: Duration = Duration::from_secs(120);
pub const MAX_OUTPUT: usize = 1024 * 1024;

pub struct Finished {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub code: Option<i32>,
    pub timed_out: bool,
    pub truncated: bool,
}

fn read_capped(mut pipe: impl Read + Send + 'static) -> std::thread::JoinHandle<(Vec<u8>, bool)> {
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut chunk = [0u8; 8192];
        let mut truncated = false;
        while let Ok(count) = pipe.read(&mut chunk) {
            if count == 0 {
                break;
            }
            let room = MAX_OUTPUT.saturating_sub(kept.len());
            kept.extend_from_slice(&chunk[..count.min(room)]);
            truncated |= count > room;
        }
        (kept, truncated)
    })
}

pub fn run(
    program: &str,
    args: &[String],
    cwd: &str,
    env: &[(&str, &Path)],
    timeout: Duration,
) -> Result<Finished, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(crate::mcp::stdio_env::base_env())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in env {
        command.env(name, value);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("cannot run {program}: {error}"))?;
    let stdout = read_capped(child.stdout.take().ok_or("no stdout")?);
    let stderr = read_capped(child.stderr.take().ok_or("no stderr")?);
    let started = Instant::now();
    let (code, timed_out) = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break (status.code(), false);
        }
        if started.elapsed() > timeout {
            kill_group(&mut child);
            break (None, true);
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let (stdout, cut_out) = stdout.join().unwrap_or_default();
    let (stderr, cut_err) = stderr.join().unwrap_or_default();
    Ok(Finished {
        stdout,
        stderr,
        code,
        timed_out,
        truncated: cut_out || cut_err,
    })
}

/// Kill the script and anything it started (its process group).
fn kill_group(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-s", "KILL", "--", &format!("-{}", child.id())])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_are_killed_at_the_limit_and_see_a_cleared_environment() {
        let dir = std::env::temp_dir();
        let started = Instant::now();
        let slow = run(
            "sh",
            &["-c".into(), "sleep 5".into()],
            dir.to_str().unwrap(),
            &[],
            Duration::from_millis(200),
        )
        .unwrap();
        assert!(slow.timed_out);
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "the whole group is killed"
        );
        let env = run(
            "sh",
            &["-c".into(), "env".into()],
            dir.to_str().unwrap(),
            &[("HUTCH_SKILL_ID", Path::new("x"))],
            TIMEOUT,
        )
        .unwrap();
        let text = String::from_utf8_lossy(&env.stdout);
        assert!(text.contains("HUTCH_SKILL_ID=x"));
        assert!(!text.contains("CARGO_PKG_NAME="), "{text}");
        let big = run(
            "sh",
            &["-c".into(), "head -c 2000000 /dev/zero".into()],
            dir.to_str().unwrap(),
            &[],
            TIMEOUT,
        )
        .unwrap();
        assert!(big.truncated && big.stdout.len() == MAX_OUTPUT);
    }
}
