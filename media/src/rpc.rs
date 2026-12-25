//! Extended RPC command dispatch for `hutch-media rpc` (kept separate from
//! `main.rs` to stay well within the 400-line file limit).

use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde_json::Value;

use hutch_media::error::{EngineError, EngineResult};
use hutch_media::nle::{self, NleExportRequest};
use hutch_media::normalize::{self, NormalizeVfrRequest};
use hutch_media::pin;
use hutch_media::qc::{self, QcRequest};
use hutch_media::script_match::{self, ScriptMatchRequest};
use hutch_media::style_measure::{self, StyleMeasureRequest};
use hutch_media::sync::{self, SyncMulticamRequest};

pub struct RpcEngine {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub relaxed: bool,
    pub cache_dir: Option<PathBuf>,
}

pub fn dispatch_extended(
    command: &str,
    engine: &RpcEngine,
    rest: Value,
) -> Option<EngineResult<Value>> {
    match command {
        "normalize_vfr" => Some(run_normalize_vfr(engine, rest)),
        "sync_multicam" => Some(run_sync_multicam(engine, rest)),
        "match_script" => Some(run_match_script(rest)),
        "nle_export" => Some(run_nle_export(rest)),
        "delivery_check" => Some(run_delivery_check(engine, rest)),
        "style_measure" => Some(run_style_measure(engine, rest)),
        _ => None,
    }
}

fn run_normalize_vfr(engine: &RpcEngine, rest: Value) -> EngineResult<Value> {
    let request: NormalizeVfrRequest = from_value(rest)?;
    let cap = pin::inspect_engine_cached(
        &engine.ffmpeg,
        &engine.ffprobe,
        engine.relaxed,
        engine.cache_dir.as_deref(),
    )?;
    let report = normalize::normalize_vfr(&engine.ffmpeg, &engine.ffprobe, &cap, &request)?;
    to_value(&report)
}

fn run_sync_multicam(engine: &RpcEngine, rest: Value) -> EngineResult<Value> {
    let request: SyncMulticamRequest = from_value(rest)?;
    let report = sync::sync_multicam(&engine.ffmpeg, &request)?;
    to_value(&report)
}

fn run_match_script(rest: Value) -> EngineResult<Value> {
    let request: ScriptMatchRequest = from_value(rest)?;
    let report = script_match::match_script(&request)?;
    to_value(&report)
}

fn run_nle_export(rest: Value) -> EngineResult<Value> {
    let request: NleExportRequest = from_value(rest)?;
    let report = nle::export_nle(&request)?;
    to_value(&report)
}

fn run_delivery_check(engine: &RpcEngine, rest: Value) -> EngineResult<Value> {
    let request: QcRequest = from_value(rest)?;
    let report = qc::run_delivery_check(&engine.ffmpeg, &engine.ffprobe, &request)?;
    to_value(&report)
}

fn run_style_measure(engine: &RpcEngine, rest: Value) -> EngineResult<Value> {
    let request: StyleMeasureRequest = from_value(rest)?;
    let report = style_measure::measure_style(&engine.ffmpeg, &engine.ffprobe, &request)?;
    to_value(&report)
}

fn from_value<T: DeserializeOwned>(value: Value) -> EngineResult<T> {
    serde_json::from_value(value)
        .map_err(|error| EngineError::new("invalid_request", error.to_string()))
}

fn to_value<T: serde::Serialize>(value: &T) -> EngineResult<Value> {
    serde_json::to_value(value)
        .map_err(|error| EngineError::new("serialization_failed", error.to_string()))
}
