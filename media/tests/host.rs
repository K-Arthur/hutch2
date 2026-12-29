mod support;

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use hutch_media::compile::RenderOptions;
use serde_json::{Value, json};

use support::{TempDir, canvas, capabilities, ffmpeg, ffprobe, fixtures, single_clip_project};

const HOST: &str = env!("CARGO_BIN_EXE_hutch-media");

struct HostProc {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: Receiver<String>,
}

impl HostProc {
    fn spawn() -> Self {
        let mut child = Command::new(HOST)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn host");
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("stdout");
        let (sender, rx) = mpsc::channel();
        thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else {
                    break;
                };
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self { child, stdin, rx }
    }

    fn send(&mut self, value: &Value) {
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{value}").expect("write request");
        stdin.flush().expect("flush");
    }

    fn send_raw(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{line}").expect("write raw");
        stdin.flush().expect("flush");
    }

    fn next_json(&self, timeout: Duration) -> Value {
        let line = self
            .rx
            .recv_timeout(timeout)
            .expect("host event before timeout");
        serde_json::from_str(&line).expect("host json")
    }

    fn next_until(&self, timeout: Duration, predicate: impl Fn(&Value) -> bool) -> Vec<Value> {
        let deadline = Instant::now() + timeout;
        let mut seen = Vec::new();
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(!remaining.is_zero(), "timed out; seen={seen:?}");
            let value = self.next_json(remaining);
            let done = predicate(&value);
            seen.push(value);
            if done {
                return seen;
            }
        }
    }

    fn close_stdin(&mut self) {
        self.stdin.take();
    }

    fn wait(mut self) -> std::process::ExitStatus {
        self.close_stdin();
        self.child.wait().expect("wait host")
    }
}

fn slow_ffmpeg(dir: &std::path::Path, pid_file: &std::path::Path) -> std::path::PathBuf {
    let real = ffmpeg();
    let body = format!(
        r#"#!/usr/bin/env python3
import os, sys, time
REAL = {real:?}
PID = {pid:?}
args = sys.argv[1:]
if any(item in ("-version", "-encoders", "-hwaccels") for item in args):
    os.execv(REAL, [REAL] + args)
with open(PID, "w", encoding="utf-8") as handle:
    handle.write(str(os.getpid()))
started = time.time()
while True:
    out = int((time.time() - started) * 1_000_000)
    sys.stdout.write("out_time_us=%d\nfps=30.0\nspeed=1.0x\nprogress=continue\n" % out)
    sys.stdout.flush()
    time.sleep(0.05)
"#,
        real = real.to_string_lossy(),
        pid = pid_file.to_string_lossy()
    );
    support::write_script(dir, "slow-ffmpeg", &body)
}

fn render_request(
    job_id: &str,
    fake: &std::path::Path,
    dir: &support::TempDir,
    fx: &support::Fixtures,
) -> Value {
    let (project, paths) =
        single_clip_project("prj_host", &fx.clip_a, 0, 1_000_000, canvas(320, 180));
    let output = dir.join(format!("{job_id}.mp4"));
    let temp = dir.join(format!("tmp-{job_id}"));
    let spec = support::render_spec(
        job_id,
        project,
        paths,
        &output,
        &temp,
        "final",
        RenderOptions {
            hw: "cpu".to_string(),
            stream_copy: "always".to_string(),
            timeout_ms: Some(10_000),
            no_progress_timeout_ms: Some(10_000),
            ..RenderOptions::default()
        },
    );
    let mut value = serde_json::to_value(&spec).expect("spec json");
    let object = value.as_object_mut().unwrap();
    object.insert("v".to_string(), json!(1));
    object.insert("cmd".to_string(), json!("render"));
    object.insert("ffmpeg".to_string(), json!(fake.to_string_lossy()));
    object.insert("ffprobe".to_string(), json!(ffprobe().to_string_lossy()));
    object.insert("relaxed_pin".to_string(), json!(true));
    value
}

fn pid_alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        std::path::Path::new(&format!("/proc/{pid}")).exists()
    }
    #[cfg(not(target_os = "linux"))]
    {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }
}

fn assert_probe_round_trip(host: &mut HostProc, fx: &support::Fixtures) {
    host.send(&json!({
        "v": 1,
        "cmd": "probe",
        "ffmpeg": ffmpeg().to_string_lossy(),
        "ffprobe": ffprobe().to_string_lossy(),
        "path": fx.clip_a.to_string_lossy(),
    }));
    let response = host.next_json(Duration::from_secs(10));
    assert_eq!(
        response.get("ok").and_then(Value::as_bool),
        Some(true),
        "{response}"
    );
    let codec = response
        .get("result")
        .and_then(|result| result.get("video"))
        .and_then(|video| video.get("codec"))
        .and_then(Value::as_str);
    assert_eq!(codec, Some("h264"));
}

fn wait_pid_gone(pid: u32, message: &str) {
    for _ in 0..40 {
        if !pid_alive(pid) {
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!("{message}: {pid}");
}

#[test]
fn host_rpc_probe_then_render_cancel_kills_child_and_cleans_output() {
    let dir = TempDir::new("host-cancel");
    let fx = fixtures(&dir.path);
    let pid_file = dir.join("slow.pid");
    let fake = slow_ffmpeg(&dir.path, &pid_file);
    let mut host = HostProc::spawn();
    assert_probe_round_trip(&mut host, &fx);
    assert!(host.wait().success());

    let mut host = HostProc::spawn();
    let request = render_request("job-cancel", &fake, &dir, &fx);
    let output = dir.join("job-cancel.mp4");
    host.send(&request);
    let started = Instant::now();
    let seen = host.next_until(Duration::from_secs(10), |value| {
        value.get("ev").and_then(Value::as_str) == Some("progress")
    });
    assert!(
        seen.iter()
            .any(|value| value.get("state").and_then(Value::as_str) == Some("probing"))
    );
    assert!(
        seen.iter()
            .any(|value| value.get("state").and_then(Value::as_str) == Some("rendering"))
    );
    let pid: u32 = std::fs::read_to_string(&pid_file)
        .expect("pid file")
        .trim()
        .parse()
        .expect("pid");
    assert!(pid_alive(pid), "fake ffmpeg should be running");
    let cancel_at = Instant::now();
    host.send(&json!({"cmd": "cancel"}));
    let tail = host.next_until(Duration::from_secs(5), |value| {
        value.get("ev").and_then(Value::as_str) == Some("terminal")
    });
    let cancel_to_terminal = cancel_at.elapsed();
    let terminal = tail.last().expect("terminal");
    assert_eq!(
        terminal.get("state").and_then(Value::as_str),
        Some("cancelled"),
        "{terminal}"
    );
    assert!(
        cancel_to_terminal < Duration::from_secs(2),
        "{cancel_to_terminal:?}"
    );
    assert!(!output.exists(), "cancelled render must remove temp output");
    wait_pid_gone(pid, "ffmpeg child survived cancellation");
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(host.wait().success());
}

#[test]
fn host_timeout_kills_running_render() {
    let dir = TempDir::new("host-timeout");
    let fx = fixtures(&dir.path);
    let pid_file = dir.join("timeout.pid");
    let fake = slow_ffmpeg(&dir.path, &pid_file);
    let mut host = HostProc::spawn();
    let mut request = render_request("job-timeout", &fake, &dir, &fx);
    let options = request
        .get_mut("options")
        .and_then(Value::as_object_mut)
        .expect("options");
    options.insert("timeout_ms".to_string(), json!(300));
    options.insert("no_progress_timeout_ms".to_string(), json!(300));
    host.send(&request);
    let tail = host.next_until(Duration::from_secs(10), |value| {
        value.get("ev").and_then(Value::as_str) == Some("terminal")
    });
    let terminal = tail.last().expect("terminal");
    assert_eq!(
        terminal.get("state").and_then(Value::as_str),
        Some("failed"),
        "{terminal}"
    );
    let code = terminal
        .get("error")
        .and_then(|error| error.get("code"))
        .and_then(Value::as_str)
        .unwrap_or("");
    assert!(
        matches!(code, "engine_timeout" | "no_progress_timeout"),
        "{terminal}"
    );
    assert!(!dir.join("job-timeout.mp4").exists());
    let pid: u32 = std::fs::read_to_string(&pid_file)
        .expect("pid")
        .trim()
        .parse()
        .expect("pid");
    assert!(!pid_alive(pid), "timeout must kill ffmpeg");
    assert!(host.wait().success());
}

#[test]
fn host_stdin_eof_cancels_running_render() {
    let dir = TempDir::new("host-eof");
    let fx = fixtures(&dir.path);
    let pid_file = dir.join("eof.pid");
    let fake = slow_ffmpeg(&dir.path, &pid_file);
    let mut host = HostProc::spawn();
    let request = render_request("job-eof", &fake, &dir, &fx);
    host.send(&request);
    host.next_until(Duration::from_secs(10), |value| {
        value.get("ev").and_then(Value::as_str) == Some("progress")
    });
    let pid: u32 = std::fs::read_to_string(&pid_file)
        .expect("pid")
        .trim()
        .parse()
        .expect("pid");
    host.close_stdin();
    let tail = host.next_until(Duration::from_secs(5), |value| {
        value.get("ev").and_then(Value::as_str) == Some("terminal")
    });
    let state = tail
        .last()
        .and_then(|value| value.get("state"))
        .and_then(Value::as_str);
    assert_eq!(state, Some("cancelled"));
    assert!(!dir.join("job-eof.mp4").exists());
    assert!(host.wait().success());
    wait_pid_gone(pid, "ffmpeg child survived stdin EOF cancellation");
}

#[test]
fn host_rejects_malformed_requests_and_missing_sources() {
    let dir = TempDir::new("host-bad-json");
    let mut host = HostProc::spawn();
    host.send_raw("not json");
    let response = host.next_json(Duration::from_secs(5));
    assert_eq!(response.get("ok").and_then(Value::as_bool), Some(false));
    assert_eq!(
        response.pointer("/error/code").and_then(Value::as_str),
        Some("invalid_json")
    );
    assert!(host.wait().success());
    let mut host = HostProc::spawn();
    host.send(&json!({
        "v": 1,
        "cmd": "probe",
        "ffmpeg": ffmpeg().to_string_lossy(),
        "ffprobe": ffprobe().to_string_lossy(),
        "path": dir.join("missing.mp4").to_string_lossy(),
    }));
    let response = host.next_json(Duration::from_secs(10));
    assert_eq!(
        response.pointer("/error/code").and_then(Value::as_str),
        Some("source_missing")
    );
    assert!(host.wait().success());
}

#[test]
fn host_rejects_an_unpinned_binary() {
    let dir = TempDir::new("host-unpinned");
    let fx = fixtures(&dir.path);
    let fake = support::write_script(
        &dir.path,
        "fake-ffmpeg-version",
        "#!/bin/sh\necho 'ffmpeg version n1.0-fake'\nexit 0\n",
    );
    let mut request = render_request("job-unpinned", &fake, &dir, &fx);
    request
        .as_object_mut()
        .unwrap()
        .insert("relaxed_pin".to_string(), json!(false));
    let mut host = HostProc::spawn();
    host.send(&request);
    let response = host.next_json(Duration::from_secs(10));
    assert_eq!(
        response.pointer("/error/code").and_then(Value::as_str),
        Some("engine_unpinned"),
        "{response}"
    );
    assert!(host.wait().success());
}

#[test]
#[cfg_attr(
    not(pinned_engine),
    ignore = "needs the operator-supplied pinned FFmpeg n9.1 (media/upstream.lock.json hashes; not redistributed); set HUTCH_FFMPEG_BIN/HUTCH_FFPROBE_BIN to that build and run with --ignored"
)]
fn host_system_ffmpeg_matches_the_committed_pin() {
    let cap = capabilities(false);
    assert!(cap.pin.pinned, "system ffmpeg must match the committed pin");
    assert!(cap.encoders.iter().any(|name| name == "aac"));
}
