//! One-shot RPC calls to the lazy `hutch-media` host binary.

mod group;

pub(super) use self::group::{isolate, kill_tree};

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::json::{self, Json};
use crate::media::RouteError;
use crate::media::config::MediaConfig;

const MAX_CAPTURE_BYTES: u64 = 2 * 1024 * 1024;

pub fn engine_fields(config: &MediaConfig) -> Vec<(String, Json)> {
    let mut fields = vec![
        ("v".to_string(), Json::from(1)),
        ("relaxed_pin".to_string(), Json::from(config.relaxed_pin)),
    ];
    if let Some(ffmpeg) = &config.ffmpeg {
        fields.push(("ffmpeg".to_string(), Json::string(ffmpeg)));
    }
    if let Some(ffprobe) = &config.ffprobe {
        fields.push(("ffprobe".to_string(), Json::string(ffprobe)));
    }
    if let Some(dir) = &config.cache_dir {
        fields.push((
            "cache_dir".to_string(),
            Json::string(dir.to_string_lossy().to_string()),
        ));
    }
    fields.push(("nice".to_string(), Json::from(u64::from(config.nice))));
    fields
}

pub fn request_object(
    command: &str,
    config: &MediaConfig,
    mut fields: Vec<(String, Json)>,
) -> Json {
    let mut entries = engine_fields(config);
    entries.push(("cmd".to_string(), Json::string(command)));
    entries.append(&mut fields);
    Json::Object(entries)
}

pub fn host_error_to_route(error: &Json) -> RouteError {
    let code = error
        .get("code")
        .and_then(Json::as_str)
        .unwrap_or("media_engine_error")
        .to_string();
    let message = error
        .get("message")
        .and_then(Json::as_str)
        .unwrap_or("media host reported an error")
        .to_string();
    (status_for_code(&code), code, message)
}

pub fn status_for_code(code: &str) -> u16 {
    match code {
        "invalid_request"
        | "invalid_project"
        | "invalid_render_spec"
        | "invalid_render_options"
        | "invalid_analysis_request"
        | "invalid_thumbnail_request"
        | "invalid_verify_request"
        | "invalid_otio"
        | "invalid_json"
        | "unsupported_speed"
        | "unsupported_reframe_mode"
        | "path_outside_workspace"
        | "output_overwrites_source" => 400,
        "source_missing" | "project_not_found" => 404,
        "unsupported_media" | "probe_failed" => 422,
        "output_exists" | "output_dir_missing" => 409,
        "disk_full" => 507,
        "engine_missing"
        | "ffmpeg_missing"
        | "ffprobe_missing"
        | "engine_unpinned"
        | "encoder_unavailable" => 503,
        "engine_timeout" | "no_progress_timeout" => 504,
        _ => 502,
    }
}

struct Captured {
    stdout: String,
    stderr: String,
    status: Option<i32>,
    timed_out: bool,
}

pub fn one_shot(host_bin: &Path, request: &Json, timeout_ms: u64) -> Result<Json, RouteError> {
    let timeout = Duration::from_millis(timeout_ms.clamp(500, 600_000));
    let captured = run_host(host_bin, request, timeout)?;
    if captured.timed_out {
        return Err((
            504,
            "media_host_timeout".to_string(),
            "media host did not answer in time".to_string(),
        ));
    }
    parse_response(&captured)
}

fn run_host(host_bin: &Path, request: &Json, timeout: Duration) -> Result<Captured, RouteError> {
    let mut command = Command::new(host_bin);
    isolate(&mut command);
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            (
                503,
                "media_host_spawn_failed".to_string(),
                format!("cannot start {}: {error}", host_bin.display()),
            )
        })?;
    let mut stdin = child.stdin.take().ok_or_else(|| {
        (
            502,
            "media_host_protocol".to_string(),
            "media host stdin unavailable".to_string(),
        )
    })?;
    let _ = stdin.write_all(format!("{request}\n").as_bytes());
    let _ = stdin.flush();
    drop(stdin);
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out_reader = thread::spawn(move || read_bounded(stdout));
    let err_reader = thread::spawn(move || read_bounded(stderr));
    let started = Instant::now();
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) if started.elapsed() >= timeout => {
                timed_out = true;
                kill_tree(&mut child);
                break None;
            }
            Ok(None) => thread::sleep(Duration::from_millis(5)),
            Err(_) => {
                kill_tree(&mut child);
                break None;
            }
        }
    };
    Ok(Captured {
        stdout: out_reader.join().unwrap_or_default(),
        stderr: err_reader.join().unwrap_or_default(),
        status,
        timed_out,
    })
}

fn parse_response(captured: &Captured) -> Result<Json, RouteError> {
    let line = captured.stdout.lines().next().unwrap_or("").trim();
    if line.is_empty() {
        return Err((
            502,
            "media_host_protocol".to_string(),
            format!(
                "media host exited with {:?} and no response: {}",
                captured.status,
                tail(&captured.stderr, 500)
            ),
        ));
    }
    let response = json::parse(line).map_err(|error| {
        (
            502,
            "media_host_protocol".to_string(),
            format!("media host returned invalid JSON: {error}"),
        )
    })?;
    if response.get("ok").and_then(Json::as_bool) == Some(true) {
        Ok(response.get("result").cloned().unwrap_or(Json::Null))
    } else {
        let error = response.get("error").cloned().unwrap_or(Json::Null);
        Err(host_error_to_route(&error))
    }
}

fn read_bounded(handle: Option<impl Read>) -> String {
    let Some(handle) = handle else {
        return String::new();
    };
    let mut bytes = Vec::new();
    let _ = handle.take(MAX_CAPTURE_BYTES).read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).to_string()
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

#[cfg(test)]
mod tests {
    use super::status_for_code;

    #[test]
    fn corrupt_media_private_and_disk_full_map_to_actionable_statuses() {
        assert_eq!(status_for_code("source_missing"), 404);
        assert_eq!(status_for_code("unsupported_media"), 422);
        assert_eq!(status_for_code("probe_failed"), 422);
        assert_eq!(status_for_code("disk_full"), 507);
        assert_eq!(status_for_code("engine_timeout"), 504);
    }
}
