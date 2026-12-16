#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use hutch_daemon::json::Json;
use hutch_daemon::sha256;

use crate::support::{Harness, TOKEN};

pub fn run_id(run: &Json) -> String {
    run.get("id")
        .and_then(Json::as_str)
        .expect("run id")
        .to_string()
}

pub fn events(detail: &Json) -> Vec<Json> {
    detail
        .get("events")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default()
}

pub fn unmapped(detail: &Json) -> Vec<Json> {
    detail
        .get("unmapped")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default()
}

pub fn event_of<'a>(events: &'a [Json], kind: &str) -> Option<&'a Json> {
    events
        .iter()
        .find(|event| event.get("type").and_then(Json::as_str) == Some(kind))
}

pub fn find_artifact<'a>(records: &'a [Json], run_id: &str) -> Option<&'a Json> {
    records.iter().find(|record| {
        record.get("run_id").and_then(Json::as_str) == Some(run_id)
            && record.get("source").and_then(Json::as_str) == Some("hutch:coding")
            && record
                .get("raw")
                .and_then(|raw| raw.get("artifact_kind"))
                .and_then(Json::as_str)
                == Some("coding_diff")
    })
}

pub fn binding<'a>(records: &'a [Json], run_id: &str) -> Option<&'a Json> {
    records.iter().find(|record| {
        record.get("run_id").and_then(Json::as_str) == Some(run_id)
            && record.get("source").and_then(Json::as_str) == Some("hutch:coding")
            && record
                .get("raw")
                .and_then(|raw| raw.get("binding_kind"))
                .and_then(Json::as_str)
                == Some("coding_run_binding")
    })
}

pub fn trace_lines(app_data: &Path, run_id: &str) -> usize {
    let path = app_data
        .join("coding/runs")
        .join(run_id)
        .join("trace.jsonl");
    std::fs::read_to_string(path)
        .expect("trace")
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count()
}

pub fn acp_record_counts(detail: &Json) -> (usize, usize) {
    let acp_events = events(detail)
        .iter()
        .filter(|event| {
            event
                .get("source")
                .and_then(|source| source.get("kind"))
                .and_then(Json::as_str)
                == Some("acp")
        })
        .count();
    let acp_unmapped = unmapped(detail)
        .iter()
        .filter(|record| record.get("source").and_then(Json::as_str) == Some("acp"))
        .count();
    (acp_events, acp_unmapped)
}

pub fn process_alive(pid: u32) -> bool {
    PathBuf::from(format!("/proc/{pid}")).exists()
}

pub fn parse_log(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

pub fn wait_process_gone(pid: u32) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if !process_alive(pid) {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("child process {pid} is still alive");
}

pub fn assert_lossless(harness: &Harness, detail: &Json, id: &str) {
    let (events_count, unmapped_count) = acp_record_counts(detail);
    let raw = trace_lines(&harness.app_data, id);
    assert_eq!(
        raw,
        events_count + unmapped_count,
        "raw ACP lines {raw} != acp events {events_count} + unmapped {unmapped_count}"
    );
}

pub fn assert_permission_config(binding_raw: &Json) -> (String, u32) {
    let config_path = binding_raw
        .get("config_path")
        .and_then(Json::as_str)
        .expect("config path");
    let hash = binding_raw
        .get("config_sha256")
        .and_then(Json::as_str)
        .expect("config hash");
    assert_eq!(
        sha256::sha256_file(Path::new(config_path)).expect("config hash"),
        hash
    );
    let config =
        hutch_daemon::json::parse(&std::fs::read_to_string(config_path).expect("config text"))
            .expect("config json");
    let permission = config.get("permission").expect("permission block");
    for key in [
        "edit",
        "bash",
        "webfetch",
        "external_directory",
        "doom_loop",
    ] {
        assert_eq!(
            permission.get(key).and_then(Json::as_str),
            Some("ask"),
            "permission.{key} is not ask"
        );
    }
    assert_eq!(config.get("share").and_then(Json::as_str), Some("disabled"));
    let pid = binding_raw.get("pid").and_then(Json::as_u32).expect("pid");
    (config_path.to_string(), pid)
}

pub fn cancel_run(port: u16, id: &str) -> (u16, Json) {
    let (status, body) =
        crate::support::call(port, "POST", &format!("/v1/runs/{id}/cancel"), None, "");
    let value = hutch_daemon::json::parse(&body).unwrap_or(Json::Null);
    (status, value)
}

pub fn authorization_extra() -> (&'static str, String) {
    ("Authorization", format!("Bearer {TOKEN}"))
}

pub fn acp_counts(detail: &Json) -> (usize, usize) {
    (
        events(detail)
            .iter()
            .filter(|event| {
                event
                    .get("source")
                    .and_then(|source| source.get("kind"))
                    .and_then(Json::as_str)
                    == Some("acp")
            })
            .count(),
        unmapped(detail)
            .iter()
            .filter(|record| record.get("source").and_then(Json::as_str) == Some("acp"))
            .count(),
    )
}

pub fn run_tests(workspace: &Path) -> bool {
    Command::new("python3")
        .args(["-m", "unittest", "-v"])
        .current_dir(workspace)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

pub fn wait_gone(pid: u32) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if !PathBuf::from(format!("/proc/{pid}")).exists() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("opencode pid {pid} still alive");
}

pub fn opencode_acp_processes() -> Vec<String> {
    let output = Command::new("ps").args(["-eo", "pid,args"]).output().ok();
    let mut lines = Vec::new();
    if let Some(output) = output {
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            if line.contains("opencode acp") {
                lines.push(line.trim().to_string());
            }
        }
    }
    lines.sort();
    lines
}
