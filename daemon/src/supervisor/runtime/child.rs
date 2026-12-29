use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::supervisor::state::{DaemonState, ExitRecord, FailureKind, IntendedState};
use crate::supervisor::{Pin, StartReceipt, SupervisorError};

use super::barrier::ExitBarrier;
use super::config::ensure_config_dir;
use super::{
    CurrentChild, Shared, WriterCommand, failure_kind, handle_incoming, lock, persist_locked,
    record_failure, request, resolve_binary,
};

pub(crate) fn spawn_child_locked(
    shared: &Arc<Shared>,
    restarted: bool,
) -> Result<StartReceipt, SupervisorError> {
    let (binary, pin) = prepare_binary(shared)?;
    let (config_dir, agents, config_text) = prepare_config(shared)?;
    {
        let mut state = lock(&shared.inner);
        state.daemon = DaemonState::Starting;
        state.pid = None;
        persist_locked(shared, &mut state);
    }
    shared.changed.notify_all();
    let current = match spawn_process(shared, &binary, &config_dir, &agents) {
        Ok(current) => current,
        Err(error) => {
            record_failure(shared, FailureKind::SpawnFailed, error.to_string());
            return Err(error);
        }
    };
    *lock(&shared.rendered_agents) = agents;
    *lock(&shared.rendered_config) = config_text;
    {
        let mut state = lock(&shared.inner);
        state.pid = Some(current.pid);
        persist_locked(shared, &mut state);
    }
    shared.changed.notify_all();
    shared.log.note(&format!(
        "starting pid={} binary={} pin={}",
        current.pid,
        binary.display(),
        pin.short_commit()
    ));
    await_ready(shared, current, restarted)
}

fn prepare_binary(shared: &Arc<Shared>) -> Result<(PathBuf, Pin), SupervisorError> {
    let (binary, pin) = resolve_binary(shared)?;
    let cache = crate::supervisor::pin_cache::cache_path(
        &crate::supervisor::paths::binaries_dir(&shared.config.app_data),
        &binary,
    );
    if let Err(error) = pin.verify_cached(&binary, &cache) {
        record_failure(shared, failure_kind(&error), error.to_string());
        return Err(error.into());
    }
    Ok((binary, pin))
}

fn prepare_config(shared: &Arc<Shared>) -> Result<(PathBuf, Vec<String>, String), SupervisorError> {
    let config_dir = shared
        .config
        .config_dir
        .clone()
        .unwrap_or_else(|| crate::supervisor::paths::config_dir(&shared.config.app_data));
    match ensure_config_dir(
        &config_dir,
        &shared.config.app_data,
        &shared.proxy_base,
        shared.config.bridge_command.as_deref(),
        &shared.log,
    ) {
        Ok((_, agents, text)) => Ok((config_dir, agents, text)),
        Err(error) => {
            let message = format!(
                "cannot prepare ZeroClaw config at {}: {error}",
                config_dir.display()
            );
            record_failure(shared, FailureKind::SpawnFailed, message);
            Err(SupervisorError::Io {
                context: "prepare ZeroClaw config".to_string(),
                source: error,
            })
        }
    }
}

fn await_ready(
    shared: &Arc<Shared>,
    current: CurrentChild,
    restarted: bool,
) -> Result<StartReceipt, SupervisorError> {
    let started = Instant::now();
    match request(
        shared,
        "initialize",
        super::acp::initialize_params(),
        shared.config.start_timeout,
    ) {
        Ok(_) => {
            let millis = started.elapsed().as_millis() as u64;
            {
                let mut state = lock(&shared.inner);
                state.mark_ready(millis, restarted);
                persist_locked(shared, &mut state);
            }
            shared.changed.notify_all();
            shared
                .log
                .note(&format!("ready pid={} after {millis} ms", current.pid));
            Ok(StartReceipt {
                pid: current.pid,
                start_to_ready_ms: millis,
                restarted,
            })
        }
        Err(error) => handshake_failed(shared, current, error),
    }
}

fn handshake_failed(
    shared: &Arc<Shared>,
    current: CurrentChild,
    error: super::AcpError,
) -> Result<StartReceipt, SupervisorError> {
    let message = format!("initialize handshake failed: {error}");
    kill_current(shared, Some(current.generation));
    let _ = wait_for_child_gone(shared, current.generation, Duration::from_secs(1));
    let tail = shared.log.tail(shared.config.log_tail_lines);
    {
        let mut state = lock(&shared.inner);
        state.fail(FailureKind::HandshakeFailed, message.clone(), tail);
        persist_locked(shared, &mut state);
    }
    shared.changed.notify_all();
    shared.log.note(&message);
    Err(SupervisorError::Handshake { message })
}

fn spawn_process(
    shared: &Arc<Shared>,
    binary: &Path,
    config_dir: &Path,
    agents: &[String],
) -> Result<CurrentChild, SupervisorError> {
    let mut command = Command::new(binary);
    command
        .arg("acp")
        .env("ZEROCLAW_CONFIG_DIR", config_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::supervisor::agents::add_agent_tokens(shared, binary, agents, &mut command)?;
    if shared.config.bridge_command.is_some() {
        // The bridge reads these from its environment, which it inherits from
        // ZeroClaw. They never go into a file.
        command
            .env(
                crate::agent_bridge::BOOTSTRAP_ENV,
                shared.bridge.bootstrap(),
            )
            .env(crate::agent_bridge::APP_DATA_ENV, &shared.config.app_data);
    }
    let mut child = command.spawn().map_err(|error| SupervisorError::Spawn {
        binary: binary.to_path_buf(),
        message: error.to_string(),
    })?;
    let pid = child.id();
    let (stdin, stdout, stderr) =
        match (child.stdin.take(), child.stdout.take(), child.stderr.take()) {
            (Some(stdin), Some(stdout), Some(stderr)) => (stdin, stdout, stderr),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(SupervisorError::Spawn {
                    binary: binary.to_path_buf(),
                    message: "failed to capture child pipes".to_string(),
                });
            }
        };
    let child = Arc::new(Mutex::new(child));
    let generation = shared.generation.fetch_add(1, Ordering::SeqCst) + 1;
    let (writer, receiver) = mpsc::channel();
    let current = CurrentChild {
        generation,
        pid,
        child: Arc::clone(&child),
        writer,
    };
    *lock(&shared.current) = Some(current.clone());
    spawn_writer(stdin, receiver);
    let barrier = Arc::new(ExitBarrier::new(2));
    spawn_reader(Arc::clone(shared), stdout, "out", Arc::clone(&barrier));
    spawn_reader(Arc::clone(shared), stderr, "err", Arc::clone(&barrier));
    spawn_monitor(Arc::clone(shared), current.clone(), barrier);
    Ok(current)
}

fn spawn_writer(mut stdin: ChildStdin, receiver: Receiver<WriterCommand>) {
    thread::spawn(move || {
        while let Ok(command) = receiver.recv() {
            match command {
                WriterCommand::Line(line) => {
                    if writeln!(stdin, "{line}").is_err() || stdin.flush().is_err() {
                        break;
                    }
                }
                WriterCommand::Close => break,
            }
        }
        drop(stdin);
    });
}

fn spawn_reader(
    shared: Arc<Shared>,
    source: impl Read + Send + 'static,
    stream: &'static str,
    barrier: Arc<ExitBarrier>,
) {
    thread::spawn(move || {
        let reader = BufReader::new(source);
        for line in reader.lines() {
            match line {
                Ok(line) => {
                    if !shared.private.has_active() {
                        shared.log.line(stream, &line);
                    }
                    if stream == "out" {
                        handle_incoming(&shared, &line);
                    }
                }
                Err(error) => {
                    shared
                        .log
                        .line("supervisor", &format!("{stream} read error: {error}"));
                    break;
                }
            }
        }
        barrier.reader_done();
    });
}

fn spawn_monitor(shared: Arc<Shared>, current: CurrentChild, barrier: Arc<ExitBarrier>) {
    thread::spawn(move || {
        let status = wait_for_exit(&current.child);
        let (intended, daemon) = {
            let state = lock(&shared.inner);
            (state.intended, state.daemon)
        };
        let collect_tail = intended == IntendedState::Running
            && matches!(
                daemon,
                DaemonState::Starting | DaemonState::Ready | DaemonState::Restarting
            );
        barrier.wait(Duration::from_millis(500));
        let tail = if collect_tail {
            shared.log.tail(shared.config.log_tail_lines)
        } else {
            Vec::new()
        };
        remove_current(&shared, current.generation);
        lock(&shared.pending).clear();
        let allow_restart = {
            let state = lock(&shared.inner);
            matches!(state.daemon, DaemonState::Ready | DaemonState::Restarting)
        };
        let decision = {
            let mut state = lock(&shared.inner);
            let decision = state.record_exit(exit_record(status, tail), allow_restart);
            persist_locked(&shared, &mut state);
            decision
        };
        shared.changed.notify_all();
        if !decision.restart {
            return;
        }
        shared.log.note("daemon exited unexpectedly; restarting");
        thread::sleep(shared.config.restart_backoff);
        let _guard = lock(&shared.operation);
        let still_running = {
            let state = lock(&shared.inner);
            state.intended == IntendedState::Running
        };
        if shared.shutdown.load(Ordering::SeqCst) || !still_running {
            return;
        }
        if let Err(error) = spawn_child_locked(&shared, true) {
            shared.log.note(&format!("restart failed: {error}"));
        }
    });
}

fn wait_for_exit(child: &Arc<Mutex<Child>>) -> Option<ExitStatus> {
    loop {
        let outcome = {
            let mut child = lock(child);
            child.try_wait()
        };
        match outcome {
            Ok(Some(status)) => return Some(status),
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(error) => {
                eprintln!("hutch supervisor: cannot poll daemon: {error}");
                return None;
            }
        }
    }
}

fn remove_current(shared: &Arc<Shared>, generation: u64) {
    let mut current = lock(&shared.current);
    if current.as_ref().map(|child| child.generation) == Some(generation) {
        *current = None;
    }
}

fn exit_record(status: Option<ExitStatus>, tail: Vec<String>) -> ExitRecord {
    let (code, signal) = match status {
        Some(status) => (status.code(), exit_signal(&status)),
        None => (None, None),
    };
    ExitRecord {
        code,
        signal,
        log_tail: tail,
    }
}

#[cfg(unix)]
fn exit_signal(status: &ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    status.signal()
}

#[cfg(not(unix))]
fn exit_signal(_status: &ExitStatus) -> Option<i32> {
    None
}

pub(crate) fn kill_current(shared: &Arc<Shared>, generation: Option<u64>) {
    let current = lock(&shared.current).clone();
    if let Some(current) = current
        && generation.is_none_or(|wanted| wanted == current.generation)
    {
        let _ = current.writer.send(WriterCommand::Close);
        let mut child = lock(&current.child);
        let _ = child.kill();
    }
}

pub(crate) fn wait_for_child_gone(
    shared: &Arc<Shared>,
    generation: u64,
    timeout: Duration,
) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        let gone = {
            let current = lock(&shared.current);
            current.as_ref().map(|child| child.generation) != Some(generation)
        };
        if gone {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
}
