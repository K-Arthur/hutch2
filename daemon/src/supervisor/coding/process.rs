use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::json::Json;
use crate::store::TerminalState;
use crate::supervisor::coding::CodingError;
use crate::supervisor::coding::config::launch_args;
use crate::supervisor::coding::diff::snapshot::Snapshot;
use crate::supervisor::coding::permission::{self, OutsideProposal};
use crate::supervisor::coding::protocol;
use crate::supervisor::coding::settings::RunDirs;
use crate::supervisor::coding::trace::{PromptOutcome, TraceAction, TraceRecorder};

#[derive(Clone, Debug)]
pub enum Control {
    Cancel,
    Shutdown,
}

#[derive(Clone)]
pub struct StartPayload {
    pub run_id: String,
    pub prompt: String,
    pub bot_id: String,
    pub chat_id: String,
    pub workspace: PathBuf,
    pub provider: String,
    pub model: String,
    pub routing_chain: Vec<String>,
    pub routing_index: u32,
    pub dirs: RunDirs,
    pub binary: PathBuf,
}

#[derive(Clone, Debug)]
pub struct Started {
    pub session_id: String,
    pub pid: u32,
}

pub struct Spawned {
    pub control: Sender<Control>,
    pub ready: Receiver<Result<Started, CodingError>>,
    pub join: JoinHandle<()>,
    pub finished: Arc<AtomicBool>,
}

pub struct Active {
    pub child: AcpChild,
    pub inbound: Receiver<String>,
    pub trace: TraceRecorder,
    pub snapshot: Snapshot,
    pub proposals: Vec<OutsideProposal>,
    pub session_id: String,
    pub next_id: u64,
}

pub enum TurnEnd {
    Prompt(PromptOutcome),
    Aborted {
        state: TerminalState,
        detail: String,
    },
}

pub struct AcpChild {
    child: Arc<Mutex<Child>>,
    stdin: Mutex<Option<ChildStdin>>,
    pub pid: u32,
    reader: Option<JoinHandle<()>>,
    stderr: Option<JoinHandle<()>>,
}

impl AcpChild {
    pub fn spawn(
        binary: &Path,
        workspace: &Path,
        environment: &[(String, String)],
        stderr_path: &Path,
    ) -> Result<(Self, Receiver<String>), CodingError> {
        let mut command = Command::new(binary);
        command
            .args(launch_args())
            .current_dir(workspace)
            .env_remove("OPENCODE_CONFIG")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (name, value) in environment {
            command.env(name, value);
        }
        let mut child = command.spawn().map_err(|error| {
            CodingError::new(
                "backend_error",
                format!("cannot start OpenCode ({}): {error}", binary.display()),
            )
        })?;
        let pid = child.id();
        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill();
            return Err(CodingError::new(
                "backend_error",
                "OpenCode stdin pipe was not captured",
            ));
        };
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            return Err(CodingError::new(
                "backend_error",
                "OpenCode stdout pipe was not captured",
            ));
        };
        let Some(stderr) = child.stderr.take() else {
            let _ = child.kill();
            return Err(CodingError::new(
                "backend_error",
                "OpenCode stderr pipe was not captured",
            ));
        };
        let child = Arc::new(Mutex::new(child));
        let (sender, receiver) = mpsc::channel();
        let reader = spawn_reader(stdout, sender);
        let stderr = spawn_stderr(stderr, stderr_path.to_path_buf());
        Ok((
            Self {
                child,
                stdin: Mutex::new(Some(stdin)),
                pid,
                reader: Some(reader),
                stderr: Some(stderr),
            },
            receiver,
        ))
    }

    pub fn send_line(&self, line: &str) -> Result<(), CodingError> {
        let mut guard = lock(&self.stdin);
        let Some(stdin) = guard.as_mut() else {
            return Err(CodingError::new(
                "backend_error",
                "OpenCode stdin is already closed",
            ));
        };
        writeln!(stdin, "{line}")
            .and_then(|_| stdin.flush())
            .map_err(|error| {
                CodingError::new(
                    "backend_error",
                    format!("cannot write to OpenCode stdin: {error}"),
                )
            })
    }

    pub fn close_stdin(&self) {
        let mut guard = lock(&self.stdin);
        let _ = guard.take();
    }

    pub fn try_wait(&self) -> Option<std::process::ExitStatus> {
        let mut child = lock(&self.child);
        child.try_wait().ok().flatten()
    }

    pub fn wait_gone(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if self.try_wait().is_some() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn kill(&self) {
        let mut child = lock(&self.child);
        if let Ok(None) = child.try_wait() {
            let _ = child.kill();
        }
        let _ = child.wait();
    }

    pub fn shutdown_child(&self, grace: Duration) {
        self.close_stdin();
        if !self.wait_gone(grace) {
            self.kill();
        }
    }
}

impl Drop for AcpChild {
    fn drop(&mut self) {
        self.kill();
        if let Some(handle) = self.reader.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.stderr.take() {
            let _ = handle.join();
        }
    }
}

fn spawn_reader(stdout: std::process::ChildStdout, sender: Sender<String>) -> JoinHandle<()> {
    thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            match line {
                Ok(line) => {
                    if sender.send(line).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    })
}

fn spawn_stderr(stderr: std::process::ChildStderr, path: std::path::PathBuf) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok();
        let reader = BufReader::new(stderr);
        for line in reader.lines().map_while(Result::ok) {
            if let Some(file) = file.as_mut() {
                let _ = writeln!(file, "{line}");
            }
        }
    })
}

pub fn send_request(
    child: &AcpChild,
    trace: &mut TraceRecorder,
    next_id: &mut u64,
    method: &str,
    params: Json,
) -> Result<u64, CodingError> {
    *next_id += 1;
    let id = *next_id;
    let value = protocol::request_value(id, method, params);
    trace.record_outbound_request(id, method, &value)?;
    child.send_line(&value.to_string())?;
    Ok(id)
}

pub fn wait_response(
    child: &AcpChild,
    inbound: &Receiver<String>,
    trace: &mut TraceRecorder,
    wanted: u64,
    workspace: &Path,
    proposals: &mut Vec<OutsideProposal>,
    timeout: Duration,
) -> Result<Result<Json, String>, CodingError> {
    let deadline = Instant::now() + timeout;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(CodingError::new(
                "backend_error",
                "OpenCode ACP request timed out",
            ));
        }
        match inbound.recv_timeout(remaining) {
            Ok(line) => {
                for action in trace.record_inbound(&line)? {
                    match action {
                        TraceAction::Response { id, result } if id == wanted => return Ok(result),
                        TraceAction::Permission { id, params } => permission::handle_permission(
                            child, trace, &id, &params, workspace, proposals,
                        )?,
                        TraceAction::Unsupported { id, method } => {
                            permission::respond_unsupported(child, trace, &id, &method)?;
                        }
                        TraceAction::ToolActivity { tool, raw_input } => {
                            if let Some(proposal) =
                                permission::inspect_tool_activity(&tool, &raw_input, workspace)
                            {
                                permission::push_proposal(proposals, proposal);
                            }
                        }
                        _ => {}
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                return Err(CodingError::new(
                    "backend_error",
                    "OpenCode exited before answering ACP",
                ));
            }
        }
    }
}

pub fn handshake(
    child: &AcpChild,
    inbound: &Receiver<String>,
    trace: &mut TraceRecorder,
    next_id: &mut u64,
    workspace: &Path,
    proposals: &mut Vec<OutsideProposal>,
    timeout: Duration,
) -> Result<String, CodingError> {
    let id = send_request(
        child,
        trace,
        next_id,
        "initialize",
        protocol::initialize_params(),
    )?;
    wait_response(child, inbound, trace, id, workspace, proposals, timeout)?.map_err(
        |message| CodingError::new("backend_error", format!("OpenCode initialize: {message}")),
    )?;
    let id = send_request(
        child,
        trace,
        next_id,
        "session/new",
        protocol::session_new_params(workspace),
    )?;
    let result = wait_response(child, inbound, trace, id, workspace, proposals, timeout)?.map_err(
        |message| CodingError::new("backend_error", format!("OpenCode session/new: {message}")),
    )?;
    result
        .get("sessionId")
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| CodingError::new("backend_error", "session/new returned no sessionId"))
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

pub fn disconnected(cancel_sent: bool) -> TurnEnd {
    if cancel_sent {
        TurnEnd::Aborted {
            state: TerminalState::Cancelled,
            detail: "OpenCode exited after cancellation before the prompt response".to_string(),
        }
    } else {
        TurnEnd::Aborted {
            state: TerminalState::Interrupted,
            detail: "OpenCode exited unexpectedly before the prompt response".to_string(),
        }
    }
}

pub fn stop_turn(
    active: &mut Active,
    cancel_sent: &mut bool,
    state: TerminalState,
    detail: &str,
) -> TurnEnd {
    send_cancel(active, cancel_sent);
    TurnEnd::Aborted {
        state,
        detail: detail.to_string(),
    }
}

pub fn send_cancel(active: &mut Active, cancel_sent: &mut bool) {
    if *cancel_sent {
        return;
    }
    *cancel_sent = true;
    let _ = send_request(
        &active.child,
        &mut active.trace,
        &mut active.next_id,
        "session/cancel",
        protocol::session_ref_params(&active.session_id),
    );
}
