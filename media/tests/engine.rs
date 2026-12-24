mod support;

use std::collections::BTreeMap;

use hutch_media::analyze::{self, AnalyzeRequest, WhisperRequest};
use hutch_media::captions::{self, CaptionStyle, Cue, Word};
use hutch_media::otio;
use hutch_media::pin;
use hutch_media::project::{Marker, Project, validate_project};

use support::{
    TempDir, canvas, clip, cue, ffmpeg, ffprobe, fixtures, probe_fixture, single_clip_project,
    subtitle_track, video_track, write_script,
};

fn whisper_script() -> &'static str {
    r#"#!/usr/bin/env python3
import json, sys
args = sys.argv[1:]
prefix = "transcript"
index = 1
while index < len(args):
    if args[index] == "-of" and index + 1 < len(args):
        prefix = args[index + 1]
        index += 2
        continue
    index += 1
data = {
    "transcription": [{
        "offsets": {"from": 0, "to": 1500},
        "text": " hello hutch world",
        "tokens": [
            {"text": " hello", "offsets": {"from": 0, "to": 500}},
            {"text": " hutch", "offsets": {"from": 500, "to": 1000}},
            {"text": " world", "offsets": {"from": 1000, "to": 1500}},
        ],
    }]
}
with open(prefix + ".json", "w", encoding="utf-8") as handle:
    json.dump(data, handle)
"#
}

#[test]
fn probe_reports_streams_duration_and_aspect_ratio() {
    let dir = TempDir::new("probe");
    let fx = fixtures(&dir.path);
    let report = probe_fixture(&fx.clip_a);
    assert_eq!(report.video.as_ref().expect("video").codec, "h264");
    let video = report.video.as_ref().expect("video");
    assert_eq!((video.width, video.height), (320, 180));
    assert_eq!(video.fps, "30/1");
    assert!(
        report.duration_us.abs_diff(2_000_000) < 30_000,
        "{}",
        report.duration_us
    );
    assert_eq!(report.aspect_ratio, "16:9");
    assert_eq!(
        report.audio.as_ref().expect("audio").sample_rate,
        Some(48000)
    );
    assert!(report.codecs.contains(&"h264".to_string()));
    assert!(report.codecs.contains(&"aac".to_string()));
    assert_eq!(
        report.size_bytes,
        std::fs::metadata(&fx.clip_a).unwrap().len()
    );
}

fn analyze_request(path: &std::path::Path, dir: Option<&std::path::Path>) -> AnalyzeRequest {
    AnalyzeRequest {
        path: path.to_string_lossy().to_string(),
        silence_db: -35.0,
        min_silence_ms: 300,
        scene_threshold: 0.3,
        words: None,
        whisper: None,
        scenes: None,
        temp_dir: dir.map(|value| value.to_string_lossy().to_string()),
        timeout_ms: Some(20_000),
    }
}

#[test]
fn analyze_detects_silence_and_whisper_words() {
    let dir = TempDir::new("analyze-whisper");
    let fx = fixtures(&dir.path);
    let whisper = write_script(&dir.path, "fake-whisper", whisper_script());
    let model = dir.join("model.bin");
    std::fs::write(&model, b"model").unwrap();
    let mut request = analyze_request(&fx.silence, Some(&dir.path));
    request.whisper = Some(WhisperRequest {
        bin: whisper.to_string_lossy().to_string(),
        model: model.to_string_lossy().to_string(),
    });
    let report = analyze::analyze(&ffmpeg(), &ffprobe(), &request).expect("analyze");
    assert_eq!(report.silences.len(), 1, "{:?}", report.silences);
    let silence = &report.silences[0];
    assert!(
        silence.start_us > 520_000 && silence.start_us < 700_000,
        "{silence:?}"
    );
    assert!(
        silence.end_us > 1_300_000 && silence.end_us < 1_500_000,
        "{silence:?}"
    );
    assert!(report.transcript.available, "{:?}", report.transcript);
    assert_eq!(report.transcript.source, "whisper.cpp");
    assert_eq!(report.transcript.words.len(), 3);
    assert_eq!(report.transcript.words[1].start_us, 500_000);
    assert_eq!(report.transcript.cues.len(), 1);
    assert_eq!(report.transcript.cues[0].text, "hello hutch world");
}

#[test]
fn analyze_detects_scenes_and_reports_unavailable_transcript() {
    let dir = TempDir::new("analyze-scene");
    let fx = fixtures(&dir.path);
    let mut scene_request = analyze_request(&fx.scene, None);
    scene_request.words = Some(vec![Word {
        text: "provided".to_string(),
        start_us: 0,
        end_us: 400_000,
    }]);
    let scene_report = analyze::analyze(&ffmpeg(), &ffprobe(), &scene_request).expect("scene");
    assert!(
        scene_report
            .scenes
            .iter()
            .any(|at| at.abs_diff(1_000_000) < 80_000),
        "{:?}",
        scene_report.scenes
    );
    assert_eq!(scene_report.transcript.source, "provided");
    assert_eq!(scene_report.transcript.words[0].text, "provided");
    let unavailable = analyze_request(&fx.clip_a, None);
    let no_transcript = analyze::analyze(&ffmpeg(), &ffprobe(), &unavailable).expect("none");
    assert!(!no_transcript.transcript.available);
    assert_eq!(
        no_transcript.transcript.reason.as_deref(),
        Some("whisper_not_configured")
    );
}

#[test]
fn captions_group_words_and_render_styled_srt_and_ass() {
    let words = vec![
        Word {
            text: "Hello".to_string(),
            start_us: 0,
            end_us: 400_000,
        },
        Word {
            text: "world.".to_string(),
            start_us: 400_000,
            end_us: 800_000,
        },
        Word {
            text: "Second".to_string(),
            start_us: 1_000_000,
            end_us: 1_400_000,
        },
        Word {
            text: "line".to_string(),
            start_us: 1_400_000,
            end_us: 1_800_000,
        },
    ];
    let cues = captions::cues_from_words(&words);
    assert_eq!(cues.len(), 2, "{cues:?}");
    assert_eq!(cues[0].text, "Hello world.");
    let srt = captions::to_srt(&cues);
    assert!(srt.contains("00:00:00,000 --> 00:00:00,800"), "{srt}");
    assert!(srt.contains("Second line"), "{srt}");
    let styled = vec![Cue {
        id: "c1".to_string(),
        start_us: 0,
        end_us: 1_200_000,
        text: "Styled {caption}".to_string(),
        words: Vec::new(),
    }];
    let ass = captions::to_ass(&styled, 1080, 1920, &CaptionStyle::default());
    assert!(ass.contains("PlayResX: 1080"));
    assert!(ass.contains("PlayResY: 1920"));
    assert!(
        ass.contains("Dialogue: 0,0:00:00.00,0:00:01.20,Default,,0,0,0,,Styled (caption)"),
        "{ass}"
    );
    assert_eq!(captions::srt_time(3_723_456_000), "01:02:03,456");
}

#[test]
fn timeline_validation_rejects_overlap_traversal_and_unknown_fields() {
    let dir = TempDir::new("validate");
    let fx = fixtures(&dir.path);
    let (project, paths) =
        single_clip_project("prj_validate", &fx.clip_a, 0, 1_000_000, canvas(320, 180));
    validate_project(&project, &paths).expect("valid project");

    let mut overlapping = project.clone();
    overlapping.tracks.retain(|track| track.kind != "subtitle");
    overlapping.tracks[0]
        .clips
        .push(clip("clip_2", "a1", 0, 1_000_000, 500_000));
    let error = validate_project(&overlapping, &paths).expect_err("overlap");
    assert_eq!(error.code, "invalid_project");

    let mut escaped = project.clone();
    escaped.assets.get_mut("a1").unwrap().path = "../outside.mp4".to_string();
    let error = validate_project(&escaped, &paths).expect_err("escape");
    assert_eq!(error.code, "path_outside_workspace");

    let mut value = serde_json::to_value(&project).expect("json");
    value
        .as_object_mut()
        .unwrap()
        .insert("unexpected".to_string(), serde_json::json!(true));
    let parsed: Result<Project, _> = serde_json::from_value(value);
    assert!(parsed.is_err(), "unknown project field must be rejected");

    let mut missing = project.clone();
    missing.assets.clear();
    let error = validate_project(&missing, &BTreeMap::new()).expect_err("empty assets");
    assert_eq!(error.code, "invalid_project");
}

#[test]
fn otio_export_import_round_trips_supported_subset() {
    let dir = TempDir::new("otio");
    let fx = fixtures(&dir.path);
    let (mut project, paths) =
        single_clip_project("prj_otio", &fx.clip_a, 250_000, 1_750_000, canvas(320, 180));
    project.tracks.push(subtitle_track(
        "s1",
        vec![cue("cue_1", 0, 900_000, "Round trip")],
    ));
    project.markers.push(Marker {
        at_us: 500_000,
        label: "hook".to_string(),
    });
    validate_project(&project, &paths).expect("valid");
    let document = otio::export_project(&project).expect("export");
    assert_eq!(
        document.get("OTIO_SCHEMA").and_then(|v| v.as_str()),
        Some("Timeline.1")
    );
    let imported = otio::import_otio(&document, "prj_fallback").expect("import");
    assert_eq!(imported.project_id, "prj_otio");
    assert_eq!(imported.canvas.width, 320);
    assert_eq!(imported.tracks.len(), 2);
    assert_eq!(imported.tracks[0].clips.len(), 1);
    assert_eq!(imported.tracks[0].clips[0].source_in_us, 250_000);
    assert_eq!(imported.tracks[0].clips[0].source_out_us, 1_750_000);
    assert_eq!(imported.tracks[1].cues.len(), 1);
    assert_eq!(imported.tracks[1].cues[0].text, "Round trip");
    let asset = imported.assets.get("a1").expect("asset restored");
    assert_eq!(asset.kind, "video");
    assert_eq!(asset.has_audio, Some(true));
    validate_project(&imported, &paths).expect("imported valid");

    let bad = serde_json::json!({"OTIO_SCHEMA": "Clip.1"});
    assert!(otio::import_otio(&bad, "x").is_err());
    let _ = video_track;
}

/// A stand-in `ffmpeg`/`ffprobe` that logs every invocation. Version output
/// matches what the real tools print; the encoder and hwaccel listings are the
/// minimum the parser needs.
fn counting_tool(dir: &std::path::Path, name: &str, log: &std::path::Path) -> std::path::PathBuf {
    let body = format!(
        r#"#!/bin/sh
echo "$@" >> {log:?}
case "$*" in
  *-version*) echo "{name} version n9.1 Copyright (c) test" ;;
  *-encoders*) echo " V....D libx264              H.264 / AVC" ;;
  *-hwaccels*) printf 'Hardware acceleration methods:\nvaapi\n' ;;
esac
"#,
        log = log.to_string_lossy(),
    );
    write_script(dir, name, &body)
}

fn spawn_count(log: &std::path::Path) -> usize {
    std::fs::read_to_string(log).map_or(0, |text| text.lines().count())
}

#[test]
fn engine_inspection_is_cached_across_host_processes_and_rechecked_on_change() {
    let dir = TempDir::new("engine-cache");
    let log = dir.join("spawns.log");
    let ffmpeg = counting_tool(&dir.path, "ffmpeg", &log);
    let ffprobe = counting_tool(&dir.path, "ffprobe", &log);
    let cache = dir.join("cache");

    let first = pin::inspect_engine_cached(&ffmpeg, &ffprobe, true, Some(&cache)).unwrap();
    assert_eq!(
        spawn_count(&log),
        4,
        "cold: ffmpeg+ffprobe version, encoders, hwaccels"
    );
    assert_eq!(first.encoders, vec!["libx264".to_string()]);

    let second = pin::inspect_engine_cached(&ffmpeg, &ffprobe, true, Some(&cache)).unwrap();
    assert_eq!(spawn_count(&log), 4, "warm: no tool may be spawned");
    assert_eq!(
        serde_json::to_value(&first).unwrap(),
        serde_json::to_value(&second).unwrap()
    );

    // Replacing a binary changes its hash, so the cache must not be trusted.
    let patched = std::fs::read_to_string(&ffmpeg).unwrap() + "# rebuilt\n";
    std::fs::write(&ffmpeg, patched).unwrap();
    pin::inspect_engine_cached(&ffmpeg, &ffprobe, true, Some(&cache)).unwrap();
    assert_eq!(spawn_count(&log), 8, "changed binary must be re-inspected");

    // Without a cache directory behaviour is unchanged.
    pin::inspect_engine_cached(&ffmpeg, &ffprobe, true, None).unwrap();
    assert_eq!(spawn_count(&log), 12);
}

#[test]
fn a_cache_hit_never_bypasses_the_pin_check() {
    let dir = TempDir::new("engine-cache-pin");
    let log = dir.join("spawns.log");
    let ffmpeg = counting_tool(&dir.path, "ffmpeg", &log);
    let ffprobe = counting_tool(&dir.path, "ffprobe", &log);
    let cache = dir.join("cache");
    // Relaxed run fills the cache with an unpinned engine...
    pin::inspect_engine_cached(&ffmpeg, &ffprobe, true, Some(&cache)).unwrap();
    // ...a strict run must still refuse it, from the cache or not.
    let error = pin::inspect_engine_cached(&ffmpeg, &ffprobe, false, Some(&cache)).unwrap_err();
    assert_eq!(error.code, "engine_unpinned");
}
