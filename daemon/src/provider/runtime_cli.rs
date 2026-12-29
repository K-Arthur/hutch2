//! Bounded native-CLI execution policy.
//!
//! CLI runtimes receive only an explicit environment allowlist, never inherit
//! the daemon environment, never receive credentials in process arguments, are
//! bounded by timeout and output size, and are cancelled through an atomic flag.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const MAX_ARGS: usize = 64;
const MAX_ARG_BYTES: usize = 4096;
const MAX_PROGRAM_BYTES: usize = 1024;
const MAX_ENV_ALLOWLIST: usize = 64;
const MAX_ENV_VALUE_BYTES: usize = 8192;
const MAX_STDIN_BYTES: usize = 1024 * 1024;
const MAX_TIMEOUT_MS: u64 = 300_000;
const MAX_OUTPUT_CAP: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliExecutionSpec {
    pub program: String,
    pub args: Vec<String>,
    pub env_allowlist: Vec<String>,
    pub env: Vec<(String, String)>,
    pub stdin: Option<String>,
    pub timeout_ms: u64,
    pub max_output_bytes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliOutput {
    pub status: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub cancelled: bool,
}

/// Validate a CLI spec before any process is started. Any credential value in
/// the program, arguments or environment is refused; secrets may only arrive
/// through stdin or a provider-owned CLI session.
pub fn validate_spec(spec: &CliExecutionSpec, secrets: &[&str]) -> Result<(), String> {
    validate_program(&spec.program, secrets)?;
    validate_args(&spec.args, secrets)?;
    validate_env_allowlist(&spec.env_allowlist)?;
    validate_env(&spec.env_allowlist, &spec.env, secrets)?;
    if let Some(stdin) = &spec.stdin
        && stdin.len() > MAX_STDIN_BYTES
    {
        return Err("CLI stdin exceeds the 1 MiB bound".to_string());
    }
    if spec.timeout_ms == 0 || spec.timeout_ms > MAX_TIMEOUT_MS {
        return Err(format!(
            "CLI timeout must be between 1 and {MAX_TIMEOUT_MS} ms"
        ));
    }
    if spec.max_output_bytes == 0 || spec.max_output_bytes > MAX_OUTPUT_CAP {
        return Err(format!(
            "CLI output bound must be between 1 and {MAX_OUTPUT_CAP} bytes"
        ));
    }
    Ok(())
}

fn validate_program(program: &str, secrets: &[&str]) -> Result<(), String> {
    if program.is_empty() || program.len() > MAX_PROGRAM_BYTES {
        return Err("CLI program must be a non-empty path up to 1024 bytes".to_string());
    }
    if program
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err("CLI program may not contain whitespace or control characters".to_string());
    }
    if contains_secret(program, secrets) {
        return Err("CLI program may not contain a credential value".to_string());
    }
    Ok(())
}

fn validate_args(args: &[String], secrets: &[&str]) -> Result<(), String> {
    if args.len() > MAX_ARGS {
        return Err(format!(
            "CLI arguments exceed the {MAX_ARGS} argument bound"
        ));
    }
    for arg in args {
        if arg.len() > MAX_ARG_BYTES {
            return Err("CLI argument exceeds 4096 bytes".to_string());
        }
        if arg
            .chars()
            .any(|ch| ch.is_control() && ch != '\t' && ch != '\n')
        {
            return Err("CLI argument contains a control character".to_string());
        }
        if contains_secret(arg, secrets) {
            return Err(
                "CLI arguments may not contain a credential value; pass secrets on stdin"
                    .to_string(),
            );
        }
    }
    Ok(())
}

fn validate_env_allowlist(names: &[String]) -> Result<(), String> {
    if names.len() > MAX_ENV_ALLOWLIST {
        return Err(format!(
            "CLI environment allowlist exceeds {MAX_ENV_ALLOWLIST} names"
        ));
    }
    for (index, name) in names.iter().enumerate() {
        if !is_env_name(name) {
            return Err(format!("CLI environment name {name} is malformed"));
        }
        if names[..index].iter().any(|existing| existing == name) {
            return Err(format!("CLI environment allowlist repeats {name}"));
        }
    }
    Ok(())
}

fn validate_env(
    allowlist: &[String],
    env: &[(String, String)],
    secrets: &[&str],
) -> Result<(), String> {
    for (name, value) in env {
        if !allowlist.iter().any(|allowed| allowed == name) {
            return Err(format!(
                "CLI environment variable {name} is not in the explicit allowlist"
            ));
        }
        if value.len() > MAX_ENV_VALUE_BYTES {
            return Err(format!("CLI environment value for {name} is too large"));
        }
        if value.contains('\0') {
            return Err(format!("CLI environment value for {name} contains NUL"));
        }
        if contains_secret(value, secrets) {
            return Err(format!(
                "CLI environment variable {name} may not contain a credential value; pass it on stdin"
            ));
        }
    }
    Ok(())
}

fn is_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_uppercase() || first == '_')
        && chars.all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_')
}

fn contains_secret(value: &str, secrets: &[&str]) -> bool {
    secrets
        .iter()
        .any(|secret| !secret.is_empty() && value.contains(secret))
}

/// Run one validated CLI invocation with no inherited environment, bounded
/// output, timeout and cancellation. Returns an error for validation or
/// process failures; timeout/cancellation are explicit flags on the output.
pub fn run_bounded(
    spec: &CliExecutionSpec,
    secrets: &[&str],
    cancel: &AtomicBool,
) -> Result<CliOutput, String> {
    validate_spec(spec, secrets)?;
    let mut child = build_command(spec)
        .spawn()
        .map_err(|error| format!("cannot start CLI program: {error}"))?;
    let stdin_writer = spawn_stdin(&mut child, spec.stdin.as_deref());
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "CLI program has no stdout pipe".to_string())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "CLI program has no stderr pipe".to_string())?;
    let limit = spec.max_output_bytes;
    let stdout_reader = spawn_reader(stdout, limit);
    let stderr_reader = spawn_reader(stderr, limit);
    let (status, timed_out, was_cancelled) = wait_bounded(&mut child, spec.timeout_ms, cancel)?;
    if let Some(writer) = stdin_writer {
        let _ = writer.join();
    }
    let stdout = join_reader(stdout_reader)?;
    let stderr = join_reader(stderr_reader)?;
    Ok(CliOutput {
        status: status.code(),
        stdout,
        stderr,
        timed_out,
        cancelled: was_cancelled,
    })
}

fn build_command(spec: &CliExecutionSpec) -> Command {
    let mut command = Command::new(&spec.program);
    command
        .args(&spec.args)
        .env_clear()
        .stdin(if spec.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in &spec.env {
        command.env(name, value);
    }
    command
}

fn spawn_stdin(
    child: &mut std::process::Child,
    input: Option<&str>,
) -> Option<std::thread::JoinHandle<()>> {
    let input = input?;
    let mut stdin = child.stdin.take()?;
    let bytes = input.as_bytes().to_vec();
    Some(std::thread::spawn(move || {
        let _ = stdin.write_all(&bytes);
    }))
}

fn wait_bounded(
    child: &mut std::process::Child,
    timeout_ms: u64,
    cancel: &AtomicBool,
) -> Result<(std::process::ExitStatus, bool, bool), String> {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok((status, false, false)),
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("cannot wait for CLI program: {error}"));
            }
        }
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let status = child
                .wait()
                .map_err(|error| format!("cannot stop cancelled CLI program: {error}"))?;
            return Ok((status, false, true));
        }
        if started.elapsed() >= Duration::from_millis(timeout_ms) {
            let _ = child.kill();
            let status = child
                .wait()
                .map_err(|error| format!("cannot stop timed-out CLI program: {error}"))?;
            return Ok((status, true, false));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

type ReaderHandle = std::thread::JoinHandle<Result<String, String>>;

fn spawn_reader<R: Read + Send + 'static>(mut reader: R, limit: usize) -> ReaderHandle {
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut buffer = [0u8; 8192];
        let mut overflow = false;
        loop {
            let read = reader
                .read(&mut buffer)
                .map_err(|error| format!("cannot read CLI output: {error}"))?;
            if read == 0 {
                break;
            }
            if kept.len() < limit {
                let take = (limit - kept.len()).min(read);
                kept.extend_from_slice(&buffer[..take]);
                if take < read {
                    overflow = true;
                }
            } else {
                overflow = true;
            }
        }
        if overflow {
            return Err(format!("CLI output exceeded the {limit} byte bound"));
        }
        Ok(String::from_utf8_lossy(&kept).into_owned())
    })
}

fn join_reader(handle: ReaderHandle) -> Result<String, String> {
    handle
        .join()
        .map_err(|_| "CLI output reader panicked".to_string())?
}
