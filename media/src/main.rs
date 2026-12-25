//! `hutch-media rpc`: single-request JSON line commands and streaming render
//! events over stdout, with cancellation lines read from stdin.

use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::thread;

mod rpc;

use serde::Deserialize;
use serde_json::{Map, Value};

use hutch_media::analyze::{self, AnalyzeRequest};
use hutch_media::compile::RenderSpec;
use hutch_media::encode;
use hutch_media::error::{EngineError, EngineResult};
use hutch_media::otio;
use hutch_media::pin;
use hutch_media::probe;
use hutch_media::proc::{self, resolve_tool};
use hutch_media::project::Project;
use hutch_media::protocol;
use hutch_media::render::{self, CancelHandle};
use hutch_media::thumbnail::{self, ThumbnailRequest};
use hutch_media::verify::{self, Expect};

struct Engine {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
    relaxed: bool,
    /// Where engine inspections are cached across host processes.
    cache_dir: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProbeWire {
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VerifyWire {
    path: String,
    #[serde(default)]
    expect: Expect,
    #[serde(default)]
    temp_dir: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OtioWire {
    direction: String,
    #[serde(default)]
    project: Option<Project>,
    #[serde(default)]
    otio: Option<Value>,
    #[serde(default)]
    project_id: Option<String>,
}

fn main() {
    let mut reader = BufReader::new(io::stdin());
    let mut line = String::new();
    let read = reader.read_line(&mut line);
    if !matches!(read, Ok(count) if count > 0) {
        print_line(protocol::error_value(
            "invalid_request",
            "hutch-media rpc expects a JSON request line on stdin",
        ));
        return;
    }
    let value = match protocol::parse_line(line.trim()) {
        Ok(value) => value,
        Err(error) => {
            print_line(protocol::failure(&error));
            return;
        }
    };
    let (command, engine, rest) = match split_envelope(&value) {
        Ok(parts) => parts,
        Err(error) => {
            print_line(protocol::failure(&error));
            return;
        }
    };
    if command == "render" {
        run_render_command(engine, rest, reader);
        return;
    }
    match run_one_shot(&command, &engine, rest) {
        Ok(result) => print_line(protocol::success(result)),
        Err(error) => print_line(protocol::failure(&error)),
    }
}

/// Request keys that configure the host and are not part of a command body.
const ENVELOPE_KEYS: [&str; 7] = [
    "v",
    "cmd",
    "ffmpeg",
    "ffprobe",
    "relaxed_pin",
    "cache_dir",
    "nice",
];

/// Apply process-wide host settings from the envelope (child priority) and
/// return the engine-inspection cache directory, if one was given.
fn apply_host_settings(object: &Map<String, Value>) -> Option<PathBuf> {
    if let Some(nice) = object.get("nice").and_then(Value::as_u64) {
        proc::set_child_niceness(u32::try_from(nice).unwrap_or(19));
    }
    object
        .get("cache_dir")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn split_envelope(value: &Value) -> EngineResult<(String, Engine, Value)> {
    let object = value
        .as_object()
        .ok_or_else(|| EngineError::new("invalid_request", "request must be an object"))?;
    let version = object.get("v").and_then(Value::as_u64).unwrap_or(0);
    if version != u64::from(protocol::PROTOCOL_VERSION) {
        return Err(EngineError::new(
            "invalid_request",
            format!("protocol version must be {}", protocol::PROTOCOL_VERSION),
        ));
    }
    let command = object
        .get("cmd")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| EngineError::new("invalid_request", "cmd is required"))?
        .to_string();
    let relaxed = object
        .get("relaxed_pin")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || std::env::var("HUTCH_MEDIA_RELAXED_PIN").is_ok_and(|value| value == "1");
    let ffmpeg = resolve_tool(
        object.get("ffmpeg").and_then(Value::as_str),
        "HUTCH_FFMPEG_BIN",
        "ffmpeg",
    )?;
    let ffprobe = resolve_tool(
        object.get("ffprobe").and_then(Value::as_str),
        "HUTCH_FFPROBE_BIN",
        "ffprobe",
    )?;
    let cache_dir = apply_host_settings(object);
    let mut rest = object.clone();
    for key in ENVELOPE_KEYS {
        rest.remove(key);
    }
    Ok((
        command,
        Engine {
            ffmpeg,
            ffprobe,
            relaxed,
            cache_dir,
        },
        Value::Object(rest),
    ))
}

fn inspect(engine: &Engine) -> EngineResult<pin::Capabilities> {
    pin::inspect_engine_cached(
        &engine.ffmpeg,
        &engine.ffprobe,
        engine.relaxed,
        engine.cache_dir.as_deref(),
    )
}

fn run_one_shot(command: &str, engine: &Engine, rest: Value) -> EngineResult<Value> {
    match command {
        "capabilities" => {
            require_empty(&rest)?;
            let capabilities = inspect(engine)?;
            Ok(encode::summarize_capabilities(&capabilities))
        }
        "probe" => {
            let wire: ProbeWire = from_value(rest)?;
            let report = probe::probe(&engine.ffprobe, Path::new(&wire.path))?;
            to_value(&report)
        }
        "analyze" => {
            let request: AnalyzeRequest = from_value(rest)?;
            let report = analyze::analyze(&engine.ffmpeg, &engine.ffprobe, &request)?;
            to_value(&report)
        }
        "verify" => {
            let wire: VerifyWire = from_value(rest)?;
            let report = verify::verify_file(
                &engine.ffmpeg,
                &engine.ffprobe,
                Path::new(&wire.path),
                &wire.expect,
                wire.temp_dir.as_deref().map(Path::new),
            )?;
            to_value(&report)
        }
        "thumbnail" => {
            let request: ThumbnailRequest = from_value(rest)?;
            let result = thumbnail::thumbnail(&engine.ffmpeg, &engine.ffprobe, &request)?;
            to_value(&result)
        }
        "otio" => run_otio(rest),
        other => {
            let rpc_engine = rpc::RpcEngine {
                ffmpeg: engine.ffmpeg.clone(),
                ffprobe: engine.ffprobe.clone(),
                relaxed: engine.relaxed,
                cache_dir: engine.cache_dir.clone(),
            };
            if let Some(result) = rpc::dispatch_extended(other, &rpc_engine, rest) {
                return result;
            }
            Err(EngineError::new(
                "unknown_command",
                format!("unknown hutch-media command {other}"),
            ))
        }
    }
}

fn run_otio(rest: Value) -> EngineResult<Value> {
    let wire: OtioWire = from_value(rest)?;
    match wire.direction.as_str() {
        "export" => {
            let project = wire
                .project
                .ok_or_else(|| EngineError::new("invalid_request", "otio export needs project"))?;
            otio::export_project(&project)
        }
        "import" => {
            let document = wire
                .otio
                .ok_or_else(|| EngineError::new("invalid_request", "otio import needs otio"))?;
            let fallback = wire
                .project_id
                .unwrap_or_else(|| "prj_imported".to_string());
            let project = otio::import_otio(&document, &fallback)?;
            to_value(&project)
        }
        other => Err(EngineError::new(
            "invalid_request",
            format!("unknown otio direction {other}"),
        )),
    }
}

fn run_render_command(engine: Engine, rest: Value, reader: BufReader<io::Stdin>) {
    let capabilities = match inspect(&engine) {
        Ok(capabilities) => capabilities,
        Err(error) => {
            emit_render_error(&rest, &error);
            return;
        }
    };
    let spec: RenderSpec = match serde_json::from_value(rest) {
        Ok(spec) => spec,
        Err(error) => {
            print_line(protocol::failure(&EngineError::new(
                "invalid_request",
                error.to_string(),
            )));
            return;
        }
    };
    let cancel = CancelHandle::new();
    spawn_cancel_reader(reader, cancel.clone());
    let mut emit = |value: Value| print_line(value);
    let _ = render::run_render(
        &spec,
        &engine.ffmpeg,
        &engine.ffprobe,
        &capabilities,
        &mut emit,
        &cancel,
    );
}

fn spawn_cancel_reader(mut reader: BufReader<io::Stdin>, cancel: CancelHandle) {
    thread::spawn(move || {
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => {
                    cancel.cancel("cancelled");
                    return;
                }
                Ok(_) => {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let is_cancel = trimmed == "cancel"
                        || serde_json::from_str::<Value>(trimmed)
                            .ok()
                            .and_then(|value| {
                                value
                                    .get("cmd")
                                    .and_then(Value::as_str)
                                    .map(|cmd| cmd == "cancel")
                            })
                            .unwrap_or(false);
                    if is_cancel {
                        cancel.cancel("cancelled");
                        return;
                    }
                }
                Err(_) => {
                    cancel.cancel("cancelled");
                    return;
                }
            }
        }
    });
}

fn emit_render_error(rest: &Value, error: &EngineError) {
    let job_id = rest
        .get("job_id")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    print_line(serde_json::json!({
        "v": 1,
        "job_id": job_id,
        "ev": "terminal",
        "state": "failed",
        "error": error,
        "verification": null,
        "artifacts": [],
        "elapsed_ms": 0,
        "encoder": "none",
        "mode": "none",
        "fallbacks": [],
        "output_path": null,
        "summary": null,
    }));
}

fn require_empty(rest: &Value) -> EngineResult<()> {
    let object = rest.as_object().map_or_else(Map::new, Clone::clone);
    if object.is_empty() {
        Ok(())
    } else {
        Err(EngineError::new(
            "invalid_request",
            format!(
                "unexpected fields: {}",
                object.keys().cloned().collect::<Vec<_>>().join(", ")
            ),
        ))
    }
}

fn from_value<T: serde::de::DeserializeOwned>(value: Value) -> EngineResult<T> {
    serde_json::from_value(value)
        .map_err(|error| EngineError::new("invalid_request", error.to_string()))
}

fn to_value<T: serde::Serialize>(value: &T) -> EngineResult<Value> {
    serde_json::to_value(value)
        .map_err(|error| EngineError::new("serialization_failed", error.to_string()))
}

fn print_line(value: Value) {
    let mut stdout = io::stdout().lock();
    let _ = writeln!(stdout, "{value}");
    let _ = stdout.flush();
}
