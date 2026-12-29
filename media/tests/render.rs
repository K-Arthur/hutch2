mod support;

use std::collections::BTreeMap;
use std::fs;
use std::time::Instant;

use hutch_media::compile::{CompileControls, build_plan};
use hutch_media::project::Project;
use hutch_media::thumbnail::{self, ThumbnailRequest};
use serde_json::Value;

use support::{
    TempDir, audio_track, canvas, capabilities, clip, cue, ffmpeg, ffprobe, fixtures,
    no_hw_options, probe_fixture, project, render_spec, run_spec, single_clip_project,
    subtitle_track, two_assets, video_track,
};

fn single_spec(
    job: &str,
    fx: &support::Fixtures,
    clip_in: u64,
    clip_out: u64,
) -> hutch_media::compile::RenderSpec {
    let dir = fx.clip_a.parent().unwrap();
    let (project, paths) =
        single_clip_project("prj_test", &fx.clip_a, clip_in, clip_out, canvas(320, 180));
    render_spec(
        job,
        project,
        paths,
        &dir.join(format!("{job}.mp4")),
        &dir.join(format!("tmp-{job}")),
        "final",
        no_hw_options(),
    )
}

fn splice_project(
    fx: &support::Fixtures,
    dir: &std::path::Path,
) -> (Project, BTreeMap<String, String>) {
    let (assets, paths) = two_assets(dir, fx);
    let clips = vec![
        clip("clip_a", "a1", 0, 1_000_000, 0),
        clip("clip_b", "a2", 0, 1_000_000, 1_000_000),
    ];
    let project = project(
        "prj_splice",
        canvas(320, 180),
        assets,
        vec![
            video_track("v1", clips),
            subtitle_track(
                "s1",
                vec![cue("cue_1", 0, 1_500_000, "Hello Hutch Captions")],
            ),
        ],
    );
    (project, paths)
}

#[test]
#[cfg_attr(
    not(pinned_engine),
    ignore = "needs the operator-supplied pinned FFmpeg n9.1 (media/upstream.lock.json hashes; not redistributed); set HUTCH_FFMPEG_BIN/HUTCH_FFPROBE_BIN to that build and run with --ignored"
)]
fn stream_copy_trim_plan_and_render() {
    let dir = TempDir::new("copy");
    let fx = fixtures(&dir.path);
    let cap = capabilities(false);
    let spec = single_spec("copy", &fx, 1_000_000, 2_000_000);
    let plan = build_plan(&spec, &ffprobe(), &cap, CompileControls::default()).expect("plan");
    assert_eq!(plan.mode, "stream_copy");
    assert!(plan.args.contains(&"copy".to_string()));
    let started = Instant::now();
    let (outcome, events) = run_spec(&spec, &cap);
    assert!(started.elapsed().as_millis() < 20_000);
    assert_eq!(outcome.state, "completed", "{outcome:?}");
    assert!(
        outcome
            .verification
            .as_ref()
            .is_some_and(|report| report.ok)
    );
    let output = dir.join("copy.mp4");
    let report = probe_fixture(&output);
    assert!(
        report.duration_us.abs_diff(1_000_000) < 100_000,
        "{}",
        report.duration_us
    );
    assert_eq!(report.video.as_ref().unwrap().codec, "h264");
    assert!(
        events
            .iter()
            .any(|event| event.get("state").and_then(Value::as_str) == Some("probing"))
    );
    assert!(
        events
            .iter()
            .any(|event| event.get("state").and_then(Value::as_str) == Some("rendering"))
    );
    assert!(
        events
            .last()
            .and_then(|event| event.get("ev"))
            .and_then(Value::as_str)
            == Some("terminal")
    );
}

#[test]
#[cfg_attr(
    not(pinned_engine),
    ignore = "needs the operator-supplied pinned FFmpeg n9.1 (media/upstream.lock.json hashes; not redistributed); set HUTCH_FFMPEG_BIN/HUTCH_FFPROBE_BIN to that build and run with --ignored"
)]
fn mid_gop_trim_transcodes_and_verifies_duration() {
    let dir = TempDir::new("mid");
    let fx = fixtures(&dir.path);
    let cap = capabilities(false);
    let spec = single_spec("mid", &fx, 500_000, 1_500_000);
    let plan = build_plan(&spec, &ffprobe(), &cap, CompileControls::default()).expect("plan");
    assert_eq!(plan.mode, "transcode");
    let (outcome, _) = run_spec(&spec, &cap);
    assert_eq!(outcome.state, "completed", "{outcome:?}");
    assert!(
        probe_fixture(&dir.join("mid.mp4"))
            .duration_us
            .abs_diff(1_000_000)
            < 160_000
    );
}

#[test]
#[cfg_attr(
    not(pinned_engine),
    ignore = "needs the operator-supplied pinned FFmpeg n9.1 (media/upstream.lock.json hashes; not redistributed); set HUTCH_FFMPEG_BIN/HUTCH_FFPROBE_BIN to that build and run with --ignored"
)]
fn stream_copy_always_falls_back_after_verification() {
    let dir = TempDir::new("always");
    let fx = fixtures(&dir.path);
    let cap = capabilities(false);
    let mut spec = single_spec("always", &fx, 500_000, 1_500_000);
    spec.options.stream_copy = "always".to_string();
    let (outcome, _) = run_spec(&spec, &cap);
    assert_eq!(outcome.state, "completed", "{outcome:?}");
    assert!(
        outcome
            .fallbacks
            .iter()
            .any(|item| item == "stream_copy->transcode")
    );
    assert!(
        probe_fixture(&dir.join("always.mp4"))
            .duration_us
            .abs_diff(1_000_000)
            < 200_000
    );
}

#[test]
#[cfg_attr(
    not(pinned_engine),
    ignore = "needs the operator-supplied pinned FFmpeg n9.1 (media/upstream.lock.json hashes; not redistributed); set HUTCH_FFMPEG_BIN/HUTCH_FFPROBE_BIN to that build and run with --ignored"
)]
fn multi_clip_splice_renders_output_and_sidecars() {
    let dir = TempDir::new("splice");
    let fx = fixtures(&dir.path);
    let cap = capabilities(false);
    let (proj, paths) = splice_project(&fx, &dir.path);
    let output = dir.join("splice.mp4");
    let spec = render_spec(
        "job-splice",
        proj,
        paths,
        &output,
        &dir.join("tmp-splice"),
        "final",
        no_hw_options(),
    );
    let (outcome, events) = run_spec(&spec, &cap);
    assert_eq!(outcome.state, "completed", "{outcome:?}");
    assert!(
        outcome
            .verification
            .as_ref()
            .is_some_and(|report| report.ok)
    );
    assert!(
        events
            .iter()
            .any(|event| event.get("ev").and_then(Value::as_str) == Some("progress"))
    );
    let report = probe_fixture(&output);
    assert!(
        report.duration_us.abs_diff(2_000_000) < 160_000,
        "{}",
        report.duration_us
    );
    assert_eq!(report.video.as_ref().unwrap().width, 320);
    assert!(report.audio.is_some());
    let artifacts: BTreeMap<_, _> = outcome
        .artifacts
        .iter()
        .map(|item| (item.kind.clone(), item.path.clone()))
        .collect();
    assert!(
        fs::read_to_string(artifacts.get("srt").expect("srt"))
            .unwrap()
            .contains("Hello Hutch Captions")
    );
    assert!(
        fs::read_to_string(artifacts.get("ass").expect("ass"))
            .unwrap()
            .contains("PlayResX: 320")
    );
}

fn frame_bytes(source: &std::path::Path, png: &std::path::Path) -> Vec<u8> {
    thumbnail::thumbnail(
        &ffmpeg(),
        &ffprobe(),
        &ThumbnailRequest {
            path: source.to_string_lossy().to_string(),
            at_us: 500_000,
            output_path: png.to_string_lossy().to_string(),
        },
    )
    .expect("frame");
    fs::read(png).unwrap()
}

#[test]
#[cfg_attr(
    not(pinned_engine),
    ignore = "needs the operator-supplied pinned FFmpeg n9.1 (media/upstream.lock.json hashes; not redistributed); set HUTCH_FFMPEG_BIN/HUTCH_FFPROBE_BIN to that build and run with --ignored"
)]
fn caption_burn_changes_frame_bytes() {
    let dir = TempDir::new("caption-frame");
    let fx = fixtures(&dir.path);
    let cap = capabilities(false);
    let (proj, paths) = splice_project(&fx, &dir.path);
    let output = dir.join("burn.mp4");
    let burn_spec = render_spec(
        "job-burn",
        proj.clone(),
        paths.clone(),
        &output,
        &dir.join("tmp-burn"),
        "final",
        no_hw_options(),
    );
    assert_eq!(run_spec(&burn_spec, &cap).0.state, "completed");
    let mut plain_options = no_hw_options();
    plain_options.captions = Some("none".to_string());
    let plain_output = dir.join("plain.mp4");
    let plain_spec = render_spec(
        "job-plain",
        proj,
        paths,
        &plain_output,
        &dir.join("tmp-plain"),
        "final",
        plain_options,
    );
    assert_eq!(run_spec(&plain_spec, &cap).0.state, "completed");
    let burned = frame_bytes(&output, &dir.join("burn.png"));
    let plain = frame_bytes(&plain_output, &dir.join("plain.png"));
    assert_ne!(burned, plain);
}

fn overlay_project(
    fx: &support::Fixtures,
    dir: &std::path::Path,
) -> (Project, BTreeMap<String, String>) {
    let (assets, paths) = two_assets(dir, fx);
    let mut overlay_clip = clip("overlay_1", "a2", 0, 1_000_000, 1_000_000);
    overlay_clip.overlay = Some(hutch_media::project::Overlay {
        x: Some(10),
        y: Some(10),
        width: Some(160),
        height: Some(90),
    });
    let mut music_clip = clip("music_1", "a2", 0, 1_500_000, 0);
    music_clip.gain_db = Some(-8.0);
    let project = project(
        "prj_polish",
        canvas(320, 180),
        assets,
        vec![
            video_track("v1", vec![clip("base_1", "a1", 0, 2_000_000, 0)]),
            video_track("v2", vec![overlay_clip]),
            audio_track(
                "a1",
                vec![clip("voice_1", "a1", 0, 2_000_000, 0)],
                Some("voice"),
                false,
            ),
            audio_track("a2", vec![music_clip], Some("music"), true),
        ],
    );
    (project, paths)
}

#[test]
#[cfg_attr(
    not(pinned_engine),
    ignore = "needs the operator-supplied pinned FFmpeg n9.1 (media/upstream.lock.json hashes; not redistributed); set HUTCH_FFMPEG_BIN/HUTCH_FFPROBE_BIN to that build and run with --ignored"
)]
fn overlay_ducking_and_loudness_render_verified() {
    let dir = TempDir::new("polish");
    let fx = fixtures(&dir.path);
    let cap = capabilities(false);
    let (proj, paths) = overlay_project(&fx, &dir.path);
    let mut options = no_hw_options();
    options.loudnorm_lufs = Some(-14.0);
    options.captions = Some("none".to_string());
    let output = dir.join("polish.mp4");
    let spec = render_spec(
        "job-polish",
        proj,
        paths,
        &output,
        &dir.join("tmp-polish"),
        "final",
        options,
    );
    let (outcome, _) = run_spec(&spec, &cap);
    assert_eq!(outcome.state, "completed", "{outcome:?}");
    let report = outcome.verification.as_ref().expect("verification");
    assert!(report.ok, "{report:?}");
    let loudness = report.loudness_lufs.expect("loudness");
    assert!((loudness - (-14.0)).abs() <= 3.0, "{loudness}");
}

#[test]
#[cfg_attr(
    not(pinned_engine),
    ignore = "needs the operator-supplied pinned FFmpeg n9.1 (media/upstream.lock.json hashes; not redistributed); set HUTCH_FFMPEG_BIN/HUTCH_FFPROBE_BIN to that build and run with --ignored"
)]
fn overlay_changes_frame_at_overlay_time() {
    let dir = TempDir::new("overlay-frame");
    let fx = fixtures(&dir.path);
    let cap = capabilities(false);
    let (proj, paths) = overlay_project(&fx, &dir.path);
    let mut options = no_hw_options();
    options.captions = Some("none".to_string());
    let overlay_out = dir.join("with-overlay.mp4");
    let spec = render_spec(
        "job-ov",
        proj,
        paths,
        &overlay_out,
        &dir.join("tmp-ov"),
        "final",
        options.clone(),
    );
    assert_eq!(run_spec(&spec, &cap).0.state, "completed");
    let (mut assets, mut base_paths) = two_assets(&dir.path, &fx);
    assets.remove("a2");
    base_paths.remove("a2");
    let base = project(
        "prj_base",
        canvas(320, 180),
        assets,
        vec![video_track(
            "v1",
            vec![clip("base_1", "a1", 0, 2_000_000, 0)],
        )],
    );
    let base_out = dir.join("base.mp4");
    let spec = render_spec(
        "job-base",
        base,
        base_paths,
        &base_out,
        &dir.join("tmp-base"),
        "final",
        options,
    );
    assert_eq!(run_spec(&spec, &cap).0.state, "completed");
    let grab = |source: &std::path::Path, png: &std::path::Path| {
        thumbnail::thumbnail(
            &ffmpeg(),
            &ffprobe(),
            &ThumbnailRequest {
                path: source.to_string_lossy().to_string(),
                at_us: 1_200_000,
                output_path: png.to_string_lossy().to_string(),
            },
        )
        .expect("grab");
        fs::read(png).unwrap()
    };
    assert_ne!(
        grab(&overlay_out, &dir.join("ov.png")),
        grab(&base_out, &dir.join("base.png"))
    );
}
