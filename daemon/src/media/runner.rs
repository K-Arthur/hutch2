//! Daemon-side render host process supervision: progress relay, cancellation,
//! daemon watchdog timeouts and child cleanup.

mod control;

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::json::{self, Json};
use crate::media::MediaService;
use crate::media::config::MediaConfig;
use crate::media::host;
use crate::media::util::set;

pub use self::control::HostControl;
use self::control::Watchdog;

enum WorkerMsg {
    Line(String),
    Eof,
}

struct HostPipes {
    child: Child,
    stdin: ChildStdin,
    stdout: Option<ChildStdout>,
    stderr: Option<ChildStderr>,
}

pub fn run_render_job(
    service: Arc<MediaService>,
    job_id: String,
    spec: Json,
    host_bin: PathBuf,
    config: MediaConfig,
    timeout_ms: u64,
    no_progress_ms: u64,
) -> Json {
    let started = Instant::now();
    let request = match build_request(&spec, &config) {
        Ok(request) => request,
        Err(event) => return event,
    };
    let mut pipes = match spawn_host(&host_bin) {
        Ok(pipes) => pipes,
        Err(event) => return event,
    };
    if let Err(error) = writeln!(pipes.stdin, "{request}").and_then(|_| pipes.stdin.flush()) {
        host::kill_tree(&mut pipes.child);
        return failed_terminal(
            "media_host_io",
            format!("cannot write render request: {error}"),
            started,
        );
    }
    let control = HostControl::new(pipes.child, pipes.stdin);
    service.attach_control(&job_id, control.clone());
    let (sender, receiver) = mpsc::channel();
    spawn_stdout_reader(pipes.stdout, sender);
    let stderr_thread = thread::spawn(move || read_stderr_tail(pipes.stderr));
    let watchdog = Watchdog::new(timeout_ms, no_progress_ms);
    let watchdog_thread = watchdog.spawn(control.clone());
    let terminal = relay_events(&service, &job_id, receiver, &watchdog);
    watchdog.finish();
    let _ = watchdog_thread.join();
    control.mark_done();
    reap_child(&control);
    let stderr_tail = stderr_thread.join().unwrap_or_default();
    finalize_event(&service, &control, terminal, &stderr_tail, started)
}

fn build_request(spec: &Json, config: &MediaConfig) -> Result<Json, Json> {
    let entries = match spec {
        Json::Object(entries) => entries.clone(),
        _ => {
            return Err(failed_terminal(
                "invalid_render_spec",
                "render spec must be an object".to_string(),
                Instant::now(),
            ));
        }
    };
    Ok(host::request_object("render", config, entries))
}

fn spawn_host(host_bin: &PathBuf) -> Result<HostPipes, Json> {
    let mut command = Command::new(host_bin);
    host::isolate(&mut command);
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            failed_terminal(
                "media_host_spawn_failed",
                format!("cannot start {}: {error}", host_bin.display()),
                Instant::now(),
            )
        })?;
    let stdin = child.stdin.take().ok_or_else(|| {
        host::kill_tree(&mut child);
        failed_terminal(
            "media_host_protocol",
            "media host stdin unavailable".to_string(),
            Instant::now(),
        )
    })?;
    Ok(HostPipes {
        stdin,
        stdout: child.stdout.take(),
        stderr: child.stderr.take(),
        child,
    })
}

fn spawn_stdout_reader(stdout: Option<ChildStdout>, sender: mpsc::Sender<WorkerMsg>) {
    let Some(stdout) = stdout else {
        let _ = sender.send(WorkerMsg::Eof);
        return;
    };
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            match line {
                Ok(line) => {
                    if sender.send(WorkerMsg::Line(line)).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = sender.send(WorkerMsg::Eof);
    });
}

fn relay_events(
    service: &Arc<MediaService>,
    job_id: &str,
    receiver: Receiver<WorkerMsg>,
    watchdog: &Watchdog,
) -> Option<Json> {
    for message in receiver {
        let WorkerMsg::Line(line) = message else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(event) = json::parse(trimmed) else {
            service.log_media(&format!("media host {job_id}: non-JSON line ignored"));
            continue;
        };
        let kind = event.get("ev").and_then(Json::as_str).unwrap_or("");
        if kind == "terminal" {
            watchdog.tick();
            return Some(event);
        }
        if kind == "state" || kind == "progress" {
            watchdog.tick();
            service.on_job_event(job_id, &event);
        }
    }
    None
}

fn reap_child(control: &HostControl) {
    let Some(mut child) = control.take_child() else {
        return;
    };
    let deadline = Instant::now() + Duration::from_millis(1500);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) if Instant::now() >= deadline => {
                host::kill_tree(&mut child);
                return;
            }
            Ok(None) => thread::sleep(Duration::from_millis(5)),
            Err(_) => {
                host::kill_tree(&mut child);
                return;
            }
        }
    }
}

fn finalize_event(
    service: &MediaService,
    control: &HostControl,
    terminal: Option<Json>,
    stderr_tail: &str,
    started: Instant,
) -> Json {
    let mut event = match terminal {
        Some(event) => event,
        None => synthesize_terminal(service, control, stderr_tail, started),
    };
    if event.get("state").and_then(Json::as_str) == Some("cancelled")
        && let Some(code @ ("engine_timeout" | "no_progress_timeout")) = control.reason().as_deref()
    {
        set(&mut event, "state", Json::string("failed"));
        set(
            &mut event,
            "error",
            Json::object(vec![
                ("code", Json::string(code)),
                ("message", Json::string(format!("render stopped: {code}"))),
                ("retryable", Json::from(false)),
            ]),
        );
    }
    event
}

fn synthesize_terminal(
    service: &MediaService,
    control: &HostControl,
    stderr_tail: &str,
    started: Instant,
) -> Json {
    let elapsed_ms = started.elapsed().as_millis() as u64;
    let reason = control.reason();
    let (state, error) = match reason.as_deref() {
        Some("cancelled") => ("cancelled", Json::Null),
        Some(code @ ("engine_timeout" | "no_progress_timeout")) => (
            "failed",
            Json::object(vec![
                ("code", Json::string(code)),
                ("message", Json::string(format!("render stopped: {code}"))),
                ("retryable", Json::from(false)),
            ]),
        ),
        _ => {
            let detail = tail(stderr_tail, 400);
            service.log_media(&format!("media host exited early: {detail}"));
            let message = if detail.is_empty() {
                "media host exited without a terminal event".to_string()
            } else {
                format!("media host exited without a terminal event: {detail}")
            };
            (
                "failed",
                Json::object(vec![
                    ("code", Json::string("media_host_exited")),
                    ("message", Json::string(message)),
                    ("retryable", Json::from(false)),
                ]),
            )
        }
    };
    Json::object(vec![
        ("v", Json::from(1)),
        ("ev", Json::string("terminal")),
        ("state", Json::string(state)),
        ("error", error),
        ("verification", Json::Null),
        ("artifacts", Json::Array(Vec::new())),
        ("fallbacks", Json::Array(Vec::new())),
        ("elapsed_ms", Json::from(elapsed_ms)),
        ("output_path", Json::Null),
        ("summary", Json::Null),
    ])
}

fn failed_terminal(code: &str, message: String, started: Instant) -> Json {
    Json::object(vec![
        ("v", Json::from(1)),
        ("ev", Json::string("terminal")),
        ("state", Json::string("failed")),
        (
            "error",
            Json::object(vec![
                ("code", Json::string(code)),
                ("message", Json::string(message)),
                ("retryable", Json::from(true)),
            ]),
        ),
        ("verification", Json::Null),
        ("artifacts", Json::Array(Vec::new())),
        ("fallbacks", Json::Array(Vec::new())),
        (
            "elapsed_ms",
            Json::from(started.elapsed().as_millis() as u64),
        ),
        ("output_path", Json::Null),
        ("summary", Json::Null),
    ])
}

fn read_stderr_tail(stderr: Option<ChildStderr>) -> String {
    let Some(stderr) = stderr else {
        return String::new();
    };
    let mut lines: VecDeque<String> = VecDeque::new();
    for line in BufReader::new(stderr).lines() {
        let Ok(line) = line else {
            break;
        };
        if lines.len() == 40 {
            lines.pop_front();
        }
        lines.push_back(tail(&line, 300));
    }
    lines.into_iter().collect::<Vec<_>>().join("\n")
}

fn tail(text: &str, chars: usize) -> String {
    let trimmed = text.trim();
    let count = trimmed.chars().count();
    if count <= chars {
        trimmed.to_string()
    } else {
        trimmed.chars().skip(count - chars).collect()
    }
}

#[allow(dead_code)]
fn _unused_join(_: JoinHandle<()>) {}
