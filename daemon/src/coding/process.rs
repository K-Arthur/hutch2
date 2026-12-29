//! ACP child process wrapper: JSONL transport, request correlation and teardown.

use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::json::Json;
use crate::scrub::SecretScrubber;

use super::caps::AgentCapabilities;
use super::engine::{EngineId, EngineLaunch};
use super::error::CodingError;
use super::protocol;

#[derive(Clone, Debug)]
pub enum ProcessEvent {
    Notification { params: Json },
    Closed { reason: String },
}

pub type RequestRouter = Arc<dyn Fn(Arc<Process>, Json, String, Json) + Send + Sync + 'static>;

pub struct Process {
    pub engine: EngineId,
    pub workspace: PathBuf,
    pub principal_id: String,
    pub pid: u32,
    pub(super) child: Mutex<Child>,
    pub(super) stdin: Mutex<Option<ChildStdin>>,
    pub(super) pending: Mutex<HashMap<u64, Sender<Result<Json, String>>>>,
    pub(super) subscribers: Mutex<HashMap<String, Sender<ProcessEvent>>>,
    next_id: AtomicU64,
    pub(super) alive: AtomicBool,
    last_used: Mutex<Instant>,
    capabilities: Mutex<Option<AgentCapabilities>>,
    pub(super) reader: Mutex<Option<JoinHandle<()>>>,
    pub(super) stderr: Mutex<Option<JoinHandle<()>>>,
    trace: Mutex<std::fs::File>,
}

type SpawnedChild = (
    Child,
    ChildStdin,
    std::process::ChildStdout,
    std::process::ChildStderr,
);

fn open_trace(runtime_dir: &std::path::Path) -> Result<std::fs::File, CodingError> {
    let path = runtime_dir.join("acp.trace.jsonl");
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|error| {
            CodingError::backend(format!("cannot open ACP trace {}: {error}", path.display()))
        })
}

fn spawn_child(
    launch: &EngineLaunch,
    workspace: &std::path::Path,
    engine: EngineId,
) -> Result<SpawnedChild, CodingError> {
    let mut command = Command::new(&launch.program);
    command
        .args(&launch.args)
        .current_dir(workspace)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in &launch.remove_env {
        command.env_remove(name);
    }
    for (name, value) in &launch.env {
        command.env(name, value);
    }
    let mut child = command.spawn().map_err(|error| {
        CodingError::unavailable(format!(
            "cannot start {} ({}): {error}",
            engine.display_name(),
            launch.program.display()
        ))
    })?;
    let stdin = child.stdin.take().ok_or_else(|| {
        let _ = child.kill();
        CodingError::backend("engine stdin pipe was not captured")
    })?;
    let stdout = child.stdout.take().ok_or_else(|| {
        let _ = child.kill();
        CodingError::backend("engine stdout pipe was not captured")
    })?;
    let stderr = child.stderr.take().ok_or_else(|| {
        let _ = child.kill();
        CodingError::backend("engine stderr pipe was not captured")
    })?;
    Ok((child, stdin, stdout, stderr))
}

impl Process {
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        engine: EngineId,
        workspace: PathBuf,
        principal_id: String,
        launch: &EngineLaunch,
        scrubber: Arc<SecretScrubber>,
        router: RequestRouter,
    ) -> Result<Arc<Self>, CodingError> {
        std::fs::create_dir_all(&launch.runtime_dir).map_err(|error| {
            CodingError::backend(format!("cannot create engine runtime dir: {error}"))
        })?;
        let trace = open_trace(&launch.runtime_dir)?;
        let (child, stdin, stdout, stderr) = spawn_child(launch, &workspace, engine)?;
        let pid = child.id();
        let stderr_path = launch.runtime_dir.join("stderr.log");
        let process = Arc::new(Self {
            engine,
            workspace,
            principal_id,
            pid,
            child: Mutex::new(child),
            stdin: Mutex::new(Some(stdin)),
            pending: Mutex::new(HashMap::new()),
            subscribers: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(0),
            alive: AtomicBool::new(true),
            last_used: Mutex::new(Instant::now()),
            capabilities: Mutex::new(None),
            reader: Mutex::new(None),
            stderr: Mutex::new(None),
            trace: Mutex::new(trace),
        });
        let stderr_scrubber = Arc::clone(&scrubber);
        let reader_handle =
            super::process_io::spawn_reader(Arc::clone(&process), stdout, scrubber, router);
        let stderr_handle =
            super::process_stderr::spawn_stderr(stderr, stderr_path, stderr_scrubber);
        *lock(&process.reader) = Some(reader_handle);
        *lock(&process.stderr) = Some(stderr_handle);
        Ok(process)
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    pub fn touch(&self) {
        *lock(&self.last_used) = Instant::now();
    }

    pub fn idle_for(&self) -> Duration {
        lock(&self.last_used).elapsed()
    }

    pub fn capabilities(&self) -> Option<AgentCapabilities> {
        lock(&self.capabilities).clone()
    }

    pub fn set_capabilities(&self, caps: AgentCapabilities) {
        *lock(&self.capabilities) = Some(caps);
    }

    pub fn send_request(
        &self,
        method: &str,
        params: Json,
    ) -> Result<Receiver<Result<Json, String>>, CodingError> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst) + 1;
        let (sender, receiver) = mpsc::channel();
        lock(&self.pending).insert(id, sender);
        let value = protocol::request_value(id, method, params);
        if let Err(error) = self.write_line(&value) {
            lock(&self.pending).remove(&id);
            return Err(error);
        }
        Ok(receiver)
    }

    pub fn send_response(&self, value: &Json) -> Result<(), CodingError> {
        self.write_line(value)
    }

    pub fn subscribe(&self, session_id: &str) -> Receiver<ProcessEvent> {
        let (sender, receiver) = mpsc::channel();
        lock(&self.subscribers).insert(session_id.to_string(), sender);
        receiver
    }

    pub fn unsubscribe(&self, session_id: &str) {
        lock(&self.subscribers).remove(session_id);
    }

    pub(super) fn fail_pending(&self, reason: &str) {
        let mut pending = lock(&self.pending);
        for (_, sender) in pending.drain() {
            let _ = sender.send(Err(reason.to_string()));
        }
    }

    pub(super) fn deliver(&self, session_id: &str, event: ProcessEvent) {
        let subscriber = lock(&self.subscribers).get(session_id).cloned();
        if let Some(sender) = subscriber {
            let _ = sender.send(event);
        }
    }

    fn write_line(&self, value: &Json) -> Result<(), CodingError> {
        let mut guard = lock(&self.stdin);
        let Some(stdin) = guard.as_mut() else {
            return Err(CodingError::backend("engine stdin is closed"));
        };
        writeln!(stdin, "{value}")
            .and_then(|_| stdin.flush())
            .map_err(|error| CodingError::backend(format!("cannot write to engine stdin: {error}")))
    }

    pub(super) fn trace_line(&self, direction: &str, value: &Json) {
        let entry = Json::object(vec![
            ("direction", Json::string(direction)),
            ("ts", Json::string(crate::time::now_rfc3339())),
            ("message", value.clone()),
        ]);
        let mut file = lock(&self.trace);
        let _ = writeln!(file, "{entry}").and_then(|_| file.flush());
    }
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
