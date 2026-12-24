use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use crate::json::Json;
use crate::persistent::CheckSpec;

use super::{check_json, confinement, tail};

const MAX_CAPTURE_BYTES: u64 = 64 * 1024;
const PIPE_DRAIN_TIMEOUT: Duration = Duration::from_secs(1);
const CANCEL_DRAIN_TIMEOUT: Duration = Duration::from_millis(200);

pub(super) fn run_command(
    argv: &[String],
    timeout_ms: u64,
    workspace: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Json {
    let spec = CheckSpec::Command {
        argv: argv.to_vec(),
        timeout_ms,
    };
    if let Err(reason) = confinement::command_confinement(workspace, argv) {
        return check_json(
            &spec,
            None,
            false,
            tail(&format!("blocked by workspace confinement: {reason}")),
        );
    }
    let Some((program, args)) = argv.split_first() else {
        return check_json(&spec, None, false, "empty command".to_string());
    };
    let mut child = match spawn_command(workspace, program, args) {
        Ok(child) => child,
        Err(error) => {
            return check_json(
                &spec,
                None,
                false,
                tail(&format!("cannot start {program}: {error}")),
            );
        }
    };
    finish_command(&spec, &mut child, timeout_ms, cancelled)
}

fn spawn_command(workspace: &Path, program: &str, args: &[String]) -> std::io::Result<Child> {
    Command::new(program)
        .args(args)
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
}

fn finish_command(
    spec: &CheckSpec,
    child: &mut Child,
    timeout_ms: u64,
    cancelled: &dyn Fn() -> bool,
) -> Json {
    let stdout = capture_pipe(child.stdout.take());
    let stderr = capture_pipe(child.stderr.take());
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let (status, interrupted, timed_out) = wait_child(child, deadline, cancelled);
    let drain = if interrupted || timed_out {
        CANCEL_DRAIN_TIMEOUT
    } else {
        PIPE_DRAIN_TIMEOUT
    };
    let output = combine_output(drain_pipe(stdout, drain), drain_pipe(stderr, drain));
    let code = status.and_then(|status| status.code());
    if interrupted {
        return check_json(
            spec,
            code,
            false,
            tail(&format!("command cancelled\n{output}")),
        );
    }
    if timed_out {
        return check_json(
            spec,
            code,
            false,
            tail(&format!("command timed out\n{output}")),
        );
    }
    check_json(
        spec,
        code,
        status.is_some_and(|status| status.success()),
        tail(&output),
    )
}

fn capture_pipe<T: Read + Send + 'static>(pipe: Option<T>) -> Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(pipe) = pipe {
            let _ = pipe.take(MAX_CAPTURE_BYTES).read_to_end(&mut bytes);
        }
        let _ = sender.send(bytes);
    });
    receiver
}

/// Drained pipes are best-effort: a background grandchild that inherited the
/// descriptors must never block cancellation or timeout reporting.
fn drain_pipe(pipe: Receiver<Vec<u8>>, timeout: Duration) -> Vec<u8> {
    pipe.recv_timeout(timeout).unwrap_or_default()
}

fn wait_child(
    child: &mut Child,
    deadline: Instant,
    cancelled: &dyn Fn() -> bool,
) -> (Option<ExitStatus>, bool, bool) {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return (Some(status), false, false),
            Ok(None) if cancelled() => {
                let _ = child.kill();
                return (child.wait().ok(), true, false);
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            Ok(None) => {
                let _ = child.kill();
                return (child.wait().ok(), false, true);
            }
            Err(_) => {
                let _ = child.kill();
                return (child.wait().ok(), false, false);
            }
        }
    }
}

fn combine_output(stdout: Vec<u8>, stderr: Vec<u8>) -> String {
    let mut text = String::from_utf8_lossy(&stdout).to_string();
    let error = String::from_utf8_lossy(&stderr);
    if !error.trim().is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&error);
    }
    text
}
