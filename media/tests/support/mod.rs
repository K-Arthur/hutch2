#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use hutch_media::captions::Cue;
use hutch_media::compile::{RenderOptions, RenderSpec};
use hutch_media::pin::{self, Capabilities};
use hutch_media::probe::{self, ProbeReport};
use hutch_media::proc::resolve_tool;
use hutch_media::project::{Asset, Canvas, Clip, Project, Reframe, SCHEMA_VERSION, Track};
use hutch_media::render::{CancelHandle, RenderOutcome, run_render};
use serde_json::Value;

mod fixtures;

#[allow(unused_imports)]
pub use fixtures::{Fixtures, fixtures};

pub struct TempDir {
    pub path: PathBuf,
}

impl TempDir {
    pub fn new(name: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "hutch-media-test-{name}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    pub fn join(&self, name: impl AsRef<Path>) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub fn ffmpeg() -> PathBuf {
    resolve_tool(None, "HUTCH_FFMPEG_BIN", "ffmpeg").expect("ffmpeg available")
}

pub fn ffprobe() -> PathBuf {
    resolve_tool(None, "HUTCH_FFPROBE_BIN", "ffprobe").expect("ffprobe available")
}

pub fn capabilities(relaxed: bool) -> Capabilities {
    pin::inspect_engine(&ffmpeg(), &ffprobe(), relaxed).expect("inspect engine")
}

pub fn run_ffmpeg(args: &[String]) {
    let output = Command::new(ffmpeg())
        .args(args)
        .output()
        .expect("run ffmpeg");
    assert!(
        output.status.success(),
        "ffmpeg failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

pub fn write_script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, body).expect("write script");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(&path).expect("meta").permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&path, permissions).expect("chmod");
    }
    path
}

pub fn probe_fixture(path: &Path) -> ProbeReport {
    probe::probe(&ffprobe(), path).expect("probe fixture")
}

pub fn video_asset(project_dir: &Path, path: &Path) -> Asset {
    let report = probe_fixture(path);
    let width = report.video.as_ref().map(|video| video.width);
    let height = report.video.as_ref().map(|video| video.height);
    let fps = report.video.as_ref().map(|video| video.fps.clone());
    Asset {
        kind: "video".to_string(),
        path: path
            .strip_prefix(project_dir)
            .unwrap_or(path)
            .to_string_lossy()
            .to_string(),
        sha256: None,
        duration_us: report.duration_us,
        codecs: report.codecs.clone(),
        width,
        height,
        has_audio: Some(report.audio.is_some()),
        fps,
        vfr: Some(report.vfr),
        hdr: report.video.as_ref().map(|video| video.hdr),
        pix_fmt: report
            .video
            .as_ref()
            .and_then(|video| video.pix_fmt.clone()),
        provenance: None,
    }
}

pub fn canvas(width: u32, height: u32) -> Canvas {
    Canvas {
        width,
        height,
        fps: "30/1".to_string(),
        color: None,
    }
}

pub fn clip(
    id: &str,
    asset: &str,
    source_in_us: u64,
    source_out_us: u64,
    timeline_in_us: u64,
) -> Clip {
    Clip {
        id: id.to_string(),
        asset: asset.to_string(),
        source_in_us,
        source_out_us,
        timeline_in_us,
        speed: None,
        reframe: None,
        overlay: None,
        gain_db: None,
        loudness_target_lufs: None,
        synthetic_media: None,
        provenance: None,
    }
}

pub fn video_track(id: &str, clips: Vec<Clip>) -> Track {
    Track {
        id: id.to_string(),
        kind: "video".to_string(),
        role: None,
        duck: false,
        clips,
        cues: Vec::new(),
        burn: None,
    }
}

pub fn audio_track(id: &str, clips: Vec<Clip>, role: Option<&str>, duck: bool) -> Track {
    Track {
        id: id.to_string(),
        kind: "audio".to_string(),
        role: role.map(str::to_string),
        duck,
        clips,
        cues: Vec::new(),
        burn: None,
    }
}

pub fn subtitle_track(id: &str, cues: Vec<Cue>) -> Track {
    Track {
        id: id.to_string(),
        kind: "subtitle".to_string(),
        role: None,
        duck: false,
        clips: Vec::new(),
        cues,
        burn: None,
    }
}

pub fn project(
    project_id: &str,
    canvas: Canvas,
    assets: BTreeMap<String, Asset>,
    tracks: Vec<Track>,
) -> Project {
    Project {
        schema_version: SCHEMA_VERSION.to_string(),
        project_id: project_id.to_string(),
        name: None,
        revision: 1,
        canvas,
        assets,
        tracks,
        markers: Vec::new(),
        outputs: Vec::new(),
        metadata: BTreeMap::new(),
    }
}

pub fn single_clip_project(
    id: &str,
    asset_path: &Path,
    clip_in: u64,
    clip_out: u64,
    canvas: Canvas,
) -> (Project, BTreeMap<String, String>) {
    let asset = video_asset(asset_path.parent().unwrap_or(asset_path), asset_path);
    let mut assets = BTreeMap::new();
    assets.insert("a1".to_string(), asset);
    let clip = clip("clip_1", "a1", clip_in, clip_out, 0);
    let project = project(id, canvas, assets, vec![video_track("v1", vec![clip])]);
    let mut paths = BTreeMap::new();
    paths.insert("a1".to_string(), asset_path.to_string_lossy().to_string());
    (project, paths)
}

pub fn render_spec(
    job_id: &str,
    project: Project,
    paths: BTreeMap<String, String>,
    output: &Path,
    temp_dir: &Path,
    kind: &str,
    options: RenderOptions,
) -> RenderSpec {
    RenderSpec {
        job_id: job_id.to_string(),
        project,
        asset_paths: paths,
        output_path: output.to_string_lossy().to_string(),
        temp_dir: temp_dir.to_string_lossy().to_string(),
        kind: kind.to_string(),
        options,
    }
}

pub fn no_hw_options() -> RenderOptions {
    RenderOptions {
        hw: "cpu".to_string(),
        ..RenderOptions::default()
    }
}

pub fn reframe(focus_x: f64, focus_y: f64) -> Reframe {
    Reframe {
        mode: "center".to_string(),
        focus_x: Some(focus_x),
        focus_y: Some(focus_y),
        zoom: None,
        keyframes: None,
    }
}

pub fn cue(id: &str, start_us: u64, end_us: u64, text: &str) -> Cue {
    Cue {
        id: id.to_string(),
        start_us,
        end_us,
        text: text.to_string(),
        words: Vec::new(),
    }
}

pub fn run_spec(spec: &RenderSpec, cap: &Capabilities) -> (RenderOutcome, Vec<Value>) {
    let mut events = Vec::new();
    let mut emit = |value: Value| events.push(value);
    let cancel = CancelHandle::new();
    let outcome = run_render(spec, &ffmpeg(), &ffprobe(), cap, &mut emit, &cancel);
    (outcome, events)
}

pub fn two_assets(
    dir: &Path,
    fixtures: &Fixtures,
) -> (BTreeMap<String, Asset>, BTreeMap<String, String>) {
    let mut assets = BTreeMap::new();
    assets.insert("a1".to_string(), video_asset(dir, &fixtures.clip_a));
    assets.insert("a2".to_string(), video_asset(dir, &fixtures.clip_b));
    let mut paths = BTreeMap::new();
    paths.insert(
        "a1".to_string(),
        fixtures.clip_a.to_string_lossy().to_string(),
    );
    paths.insert(
        "a2".to_string(),
        fixtures.clip_b.to_string_lossy().to_string(),
    );
    (assets, paths)
}
