//! Phase 4 real-world media hardening: corrupt input classification, packet
//! VFR detection, disk-full failure without retry, and bounded subprocesses.

mod support;

use std::path::Path;
use std::time::{Duration, Instant};

use hutch_media::analyze::{self, AnalyzeRequest};
use hutch_media::compile::{CompileControls, build_plan};
use hutch_media::probe;
use hutch_media::proc::run_capture_bytes;
use hutch_media::render::{CancelHandle, run_render};
use hutch_media::sync;

use support::{
    TempDir, canvas, capabilities, ffmpeg, ffprobe, fixtures, no_hw_options, render_spec,
    single_clip_project, write_script,
};

#[test]
fn corrupt_and_empty_media_fail_as_unsupported_not_panic() {
    let dir = TempDir::new("hardening-corrupt");
    let empty = dir.join("empty.mp4");
    let garbage = dir.join("garbage.mp4");
    std::fs::write(&empty, b"").unwrap();
    std::fs::write(&garbage, b"this is not a container\n").unwrap();
    for path in [&empty, &garbage] {
        let error = probe::probe(&ffprobe(), path).expect_err("corrupt probe must fail");
        assert_eq!(error.code, "unsupported_media", "{path:?}: {error:?}");
    }
    let request = AnalyzeRequest {
        path: garbage.to_string_lossy().to_string(),
        silence_db: -35.0,
        min_silence_ms: 300,
        scene_threshold: 0.3,
        words: None,
        whisper: None,
        scenes: None,
        temp_dir: None,
        timeout_ms: Some(5_000),
    };
    let error = analyze::analyze(&ffmpeg(), &ffprobe(), &request).expect_err("corrupt analyze");
    assert_eq!(error.code, "unsupported_media", "{error:?}");
    let error = sync::measure_offset(&ffmpeg(), &garbage, &garbage, 1_000, 2)
        .expect_err("corrupt sync must fail");
    assert_eq!(error.code, "sync_failed", "{error:?}");
}

fn make_packet_vfr(dir: &TempDir) -> std::path::PathBuf {
    let source = dir.join("source.mp4");
    let jittered = dir.join("screen-recording.mp4");
    run_ff(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=160x90:rate=30:duration=2",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000:duration=2",
        "-ac",
        "2",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-b:a",
        "64k",
        "-shortest",
        source.to_str().unwrap(),
    ]);
    run_ff(&[
        "-i",
        source.to_str().unwrap(),
        "-vf",
        "setpts=PTS+0.002*mod(N\\,2)/TB",
        "-fps_mode",
        "vfr",
        "-enc_time_base",
        "1/1000",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "copy",
        jittered.to_str().unwrap(),
    ]);
    jittered
}

#[test]
fn packet_vfr_is_detected_when_nominal_frame_rates_agree() {
    let dir = TempDir::new("hardening-vfr");
    let jittered = make_packet_vfr(&dir);
    let report = probe::probe(&ffprobe(), &jittered).expect("probe VFR");
    assert!(
        report.vfr,
        "packet-level jitter must mark the asset VFR even when avg/r rates agree"
    );
    let cap = capabilities(true);
    let (project, paths) =
        single_clip_project("prj_vfr", &jittered, 0, report.duration_us, canvas(160, 90));
    let spec = render_spec(
        "vfr-plan",
        project,
        paths,
        &dir.join("vfr-out.mp4"),
        &dir.join("vfr-tmp"),
        "final",
        no_hw_options(),
    );
    let plan = build_plan(&spec, &ffprobe(), &cap, CompileControls::default()).expect("plan");
    let joined = plan.args.join(" ");
    assert!(joined.contains("-fps_mode cfr"), "{joined}");
    assert!(joined.contains("aresample=async=1000"), "{joined}");
}

#[test]
#[cfg_attr(
    not(pinned_engine),
    ignore = "needs the operator-supplied pinned FFmpeg n9.1 (media/upstream.lock.json hashes; not redistributed); set HUTCH_FFMPEG_BIN/HUTCH_FFPROBE_BIN to that build and run with --ignored"
)]
fn disk_full_fails_fast_without_falling_back_or_retrying() {
    let dir = TempDir::new("hardening-disk");
    let fx = fixtures(&dir.path);
    let cap = capabilities(false);
    let fake = write_script(
        &dir.path,
        "disk-full-ffmpeg",
        "#!/bin/sh\necho 'No space left on device' >&2\nexit 1\n",
    );
    let (project, paths) =
        single_clip_project("prj_disk", &fx.clip_a, 500_000, 1_500_000, canvas(320, 180));
    let spec = render_spec(
        "disk",
        project,
        paths,
        &dir.join("disk-out.mp4"),
        &dir.join("disk-tmp"),
        "final",
        no_hw_options(),
    );
    let mut events = Vec::new();
    let mut emit = |value: serde_json::Value| events.push(value);
    let cancel = CancelHandle::new();
    let outcome = run_render(&spec, &fake, &ffprobe(), &cap, &mut emit, &cancel);
    assert_eq!(outcome.state, "failed");
    assert_eq!(
        outcome.error.as_ref().map(|error| error.code.as_str()),
        Some("disk_full"),
        "{outcome:?}"
    );
    assert!(outcome.fallbacks.is_empty(), "{:?}", outcome.fallbacks);
    assert_eq!(
        events
            .last()
            .and_then(|event| event.get("state"))
            .and_then(|state| state.as_str()),
        Some("failed")
    );
}

#[cfg(unix)]
#[test]
fn bounded_capture_kills_a_hung_child() {
    let started = Instant::now();
    let captured = run_capture_bytes(
        Path::new("/bin/sleep"),
        &["30".to_string()],
        Duration::from_millis(100),
        1024,
    )
    .expect("spawn sleep");
    assert!(captured.timed_out);
    assert!(started.elapsed() < Duration::from_secs(2));
}

fn run_ff(args: &[&str]) {
    let mut owned = vec![
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-y".to_string(),
    ];
    owned.extend(args.iter().map(|value| (*value).to_string()));
    support::run_ffmpeg(&owned);
}
