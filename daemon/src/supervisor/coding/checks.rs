//! Workspace-configured lint and test commands for the coding lane gate.
//! Commands are argv arrays run directly (no shell) and are checked through the
//! coding lane's existing confinement before execution.

use std::io::Read;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::json::Json;

pub(super) use super::checks_config::ChecksConfig;

const MAX_CAPTURE_BYTES: u64 = 64 * 1024;
const MAX_TAIL_CHARS: usize = 2000;

#[derive(Clone, Debug)]
pub(super) struct CommandResult {
    pub kind: &'static str,
    pub command: Vec<String>,
    pub exit_code: Option<i32>,
    pub passed: bool,
    pub output_tail: String,
}

pub(super) fn load(workspace: &Path) -> Result<Option<ChecksConfig>, String> {
    super::checks_config::load(workspace)
}

pub(super) fn run_commands(
    workspace: &Path,
    deadline: Instant,
    config: &ChecksConfig,
) -> Vec<CommandResult> {
    let mut results = Vec::new();
    for (kind, commands) in [("lint", &config.lint), ("test", &config.test)] {
        for command in commands {
            results.push(run_command(workspace, kind, command, deadline));
            if Instant::now() >= deadline {
                return results;
            }
        }
    }
    results
}

pub(super) fn run_test_commands(
    workspace: &Path,
    deadline: Instant,
    config: &ChecksConfig,
) -> Vec<CommandResult> {
    config
        .test
        .iter()
        .map(|command| run_command(workspace, "test", command, deadline))
        .collect()
}

fn run_command(
    workspace: &Path,
    kind: &'static str,
    command: &[String],
    deadline: Instant,
) -> CommandResult {
    if let Err(reason) = confinement(workspace, command) {
        return failed(
            kind,
            command,
            None,
            format!("blocked by coding confinement: {reason}"),
        );
    }
    let Some((program, args)) = command.split_first() else {
        return failed(kind, command, None, "empty command".to_string());
    };
    let mut child = match spawn_command(workspace, program, args) {
        Ok(child) => child,
        Err(error) => {
            return failed(
                kind,
                command,
                None,
                format!("cannot start {program}: {error}"),
            );
        }
    };
    finish_command(kind, command, &mut child, deadline)
}

fn spawn_command(
    workspace: &Path,
    program: &str,
    args: &[String],
) -> std::io::Result<std::process::Child> {
    Command::new(program)
        .args(args)
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
}

fn finish_command(
    kind: &'static str,
    command: &[String],
    child: &mut std::process::Child,
    deadline: Instant,
) -> CommandResult {
    let stdout = capture_pipe(child.stdout.take());
    let stderr = capture_pipe(child.stderr.take());
    let (status, timed_out) = wait_child(child, deadline);
    let output = combine_output(
        stdout.join().unwrap_or_default(),
        stderr.join().unwrap_or_default(),
    );
    let code = status.and_then(|status| status.code());
    if timed_out {
        return CommandResult {
            kind,
            command: command.to_vec(),
            exit_code: code,
            passed: false,
            output_tail: tail(&format!("command timed out\n{output}")),
        };
    }
    CommandResult {
        kind,
        command: command.to_vec(),
        exit_code: code,
        passed: status.is_some_and(|status| status.success()),
        output_tail: tail(&output),
    }
}

fn failed(
    kind: &'static str,
    command: &[String],
    exit_code: Option<i32>,
    output: String,
) -> CommandResult {
    CommandResult {
        kind,
        command: command.to_vec(),
        exit_code,
        passed: false,
        output_tail: tail(&output),
    }
}

fn confinement(workspace: &Path, command: &[String]) -> Result<(), String> {
    let text = command.join(" ");
    match super::permission::check_command(workspace, &text) {
        super::permission::ShellCheck::Inside => Ok(()),
        super::permission::ShellCheck::Outside { path } => Err(match path {
            Some(path) => format!("path {path} is outside the workspace"),
            None => "the command uses shell indirection outside the workspace".to_string(),
        }),
    }
}

fn capture_pipe<T: Read + Send + 'static>(pipe: Option<T>) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(pipe) = pipe {
            let _ = pipe.take(MAX_CAPTURE_BYTES).read_to_end(&mut bytes);
        }
        bytes
    })
}

fn wait_child(child: &mut std::process::Child, deadline: Instant) -> (Option<ExitStatus>, bool) {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return (Some(status), false),
            Ok(None) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            Ok(None) => {
                let _ = child.kill();
                let status = child.wait().ok();
                return (status, true);
            }
            Err(_) => {
                let _ = child.kill();
                let status = child.wait().ok();
                return (status, false);
            }
        }
    }
}

fn combine_output(stdout: Vec<u8>, stderr: Vec<u8>) -> String {
    let mut text = String::from_utf8_lossy(&stdout).to_string();
    let err = String::from_utf8_lossy(&stderr);
    if !err.trim().is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&err);
    }
    text
}

pub(super) fn tail(text: &str) -> String {
    if text.chars().count() <= MAX_TAIL_CHARS {
        return text.to_string();
    }
    let skip = text.chars().count() - MAX_TAIL_CHARS;
    text.chars().skip(skip).collect()
}

pub(super) fn all_passed(results: &[CommandResult]) -> bool {
    results.iter().all(|result| result.passed)
}

pub(super) fn results_json(results: &[CommandResult]) -> Json {
    Json::Array(
        results
            .iter()
            .map(|result| {
                Json::object(vec![
                    ("kind", Json::string(result.kind)),
                    (
                        "command",
                        Json::Array(result.command.iter().map(Json::string).collect()),
                    ),
                    ("exit_code", Json::from(result.exit_code)),
                    ("passed", Json::from(result.passed)),
                    ("output_tail", Json::string(&result.output_tail)),
                ])
            })
            .collect(),
    )
}

pub(super) fn failure_feedback(results: &[CommandResult]) -> String {
    let mut lines = vec!["Checks failed. Fix the workspace and reply when done.".to_string()];
    for result in results.iter().filter(|result| !result.passed) {
        lines.push(format!(
            "{kind} command `{}` failed (exit {:?}).",
            result.command.join(" "),
            result.exit_code,
            kind = result.kind
        ));
        if !result.output_tail.trim().is_empty() {
            lines.push(result.output_tail.clone());
        }
    }
    lines.join("\n")
}
