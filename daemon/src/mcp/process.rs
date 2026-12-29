//! Stdio child helpers: bounded stdout/stderr readers and process-tree teardown.

use std::io::{BufRead, BufReader};
use std::process::{Child, ChildStderr, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::json::{self, Json};

use super::logs::LogBuffer;

const MAX_STDERR_LINE: usize = 4096;

pub(super) fn spawn_reader(
    stdout: ChildStdout,
    max_line: usize,
    logs: Arc<LogBuffer>,
) -> (Receiver<Json>, JoinHandle<()>) {
    let (sender, receiver) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut buffer = Vec::new();
        loop {
            buffer.clear();
            match reader.read_until(b'\n', &mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            if buffer.len() > max_line {
                logs.push("[mcp] stdout line exceeded max_output_bytes; line ignored");
                continue;
            }
            let Ok(text) = std::str::from_utf8(&buffer) else {
                logs.push("[mcp] stdout contained non-UTF-8 bytes; line ignored");
                continue;
            };
            let trimmed = text.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(message) = json::parse(trimmed)
                && sender.send(message).is_err()
            {
                break;
            }
        }
    });
    (receiver, reader)
}

pub(super) fn spawn_stderr_reader(
    stderr: Option<ChildStderr>,
    logs: Arc<LogBuffer>,
) -> Option<JoinHandle<()>> {
    let stderr = stderr?;
    Some(std::thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        let mut buffer = Vec::new();
        loop {
            buffer.clear();
            match reader.read_until(b'\n', &mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            if buffer.len() > MAX_STDERR_LINE {
                buffer.truncate(MAX_STDERR_LINE);
            }
            let text = String::from_utf8_lossy(&buffer);
            logs.push(&text);
        }
    }))
}

pub(super) fn duration_secs(seconds: f64) -> Duration {
    Duration::from_secs_f64(seconds.max(0.01))
}

/// Wait briefly for a clean exit after stdin closes; then kill the process
/// group (Unix) and reap the child so no stdio server survives cancel/Drop.
pub(super) fn wait_or_kill(child: &mut Child) -> bool {
    let deadline = Instant::now() + Duration::from_millis(300);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => break,
        }
    }
    kill_process_tree(child);
    false
}

fn kill_process_tree(child: &mut Child) {
    let mut command = tree_kill_command(child.id());
    let _ = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();
}

/// The command that ends a server and everything it started. On Unix the
/// server leads its own process group, so the group is signalled. Windows has
/// no groups to signal, and `Child::kill` ends only the server itself (an
/// `npx` server leaves its `node` child running), so `taskkill /T` walks the
/// tree instead.
fn tree_kill_command(pid: u32) -> Command {
    if cfg!(windows) {
        let mut command = Command::new("taskkill");
        command.args(["/PID", &pid.to_string(), "/T", "/F"]);
        command
    } else {
        let mut command = Command::new("kill");
        command.args(["-s", "KILL", "--", &format!("-{pid}")]);
        command
    }
}

#[cfg(all(test, target_os = "linux"))]
mod group_tests {
    use super::*;
    use std::io::BufRead;
    use std::os::unix::process::CommandExt;

    #[test]
    fn killing_a_server_also_kills_what_it_started() {
        let mut child = Command::new("sh")
            .args(["-c", "sleep 30 & echo $!; wait"])
            .stdout(Stdio::piped())
            .process_group(0)
            .spawn()
            .expect("spawn");
        let mut line = String::new();
        let stdout = child.stdout.take().expect("stdout");
        std::io::BufReader::new(stdout)
            .read_line(&mut line)
            .expect("pid");
        let grandchild = line.trim().to_string();
        kill_process_tree(&mut child);
        let gone = (0..50).any(|_| {
            std::thread::sleep(Duration::from_millis(20));
            let stat =
                std::fs::read_to_string(format!("/proc/{grandchild}/stat")).unwrap_or_default();
            stat.is_empty() || stat.contains(") Z ")
        });
        assert!(gone, "process {grandchild} survived");
    }
}

#[cfg(test)]
mod tree_kill_tests {
    use super::tree_kill_command;

    #[test]
    fn the_tree_kill_names_the_whole_tree_on_each_platform() {
        let command = tree_kill_command(4120);
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        if cfg!(windows) {
            assert_eq!(command.get_program(), "taskkill");
            assert_eq!(args, ["/PID", "4120", "/T", "/F"]);
        } else {
            assert_eq!(command.get_program(), "kill");
            assert_eq!(args, ["-s", "KILL", "--", "-4120"]);
        }
    }
}
