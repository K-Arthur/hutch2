//! Bounded argv execution of the system git binary.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(crate) const GIT_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_CAPTURE: u64 = 1024 * 1024;

pub struct GitOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

pub(crate) fn run_git(workspace: &Path, args: &[&str], timeout: Duration) -> GitOutput {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(workspace)
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
        ])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_PAGER", "cat")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return GitOutput {
                success: false,
                stdout: String::new(),
                stderr: error.to_string(),
            };
        }
    };
    let stdout = capture(child.stdout.take());
    let stderr = capture(child.stderr.take());
    let deadline = Instant::now() + timeout;
    let (code, timed_out) = wait_child(&mut child, deadline);
    let out = String::from_utf8_lossy(&stdout.join().unwrap_or_default()).to_string();
    let err = String::from_utf8_lossy(&stderr.join().unwrap_or_default()).to_string();
    GitOutput {
        success: !timed_out && code == Some(0),
        stdout: out,
        stderr: if timed_out {
            format!("git timed out\n{err}")
        } else {
            err
        },
    }
}

fn capture<T: Read + Send + 'static>(pipe: Option<T>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(pipe) = pipe {
            let _ = pipe.take(MAX_CAPTURE).read_to_end(&mut bytes);
        }
        bytes
    })
}

fn wait_child(child: &mut std::process::Child, deadline: Instant) -> (Option<i32>, bool) {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return (status.code(), false),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            Ok(None) => {
                let _ = child.kill();
                let status = child.wait().ok();
                return (status.and_then(|item| item.code()), true);
            }
            Err(_) => return (None, true),
        }
    }
}
