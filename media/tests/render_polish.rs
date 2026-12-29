mod support;

use std::collections::BTreeMap;
use std::fs;

use hutch_media::compile::{CompileControls, RenderOptions, build_plan};
use hutch_media::thumbnail::{self, ThumbnailRequest};

use support::{
    TempDir, canvas, capabilities, clip, ffmpeg, ffprobe, fixtures, no_hw_options, probe_fixture,
    project, reframe, render_spec, run_spec, single_clip_project, two_assets, video_track,
};

fn reframe_spec(
    dir: &support::TempDir,
    fx: &support::Fixtures,
    label: &str,
    width: u32,
    height: u32,
) -> hutch_media::compile::RenderSpec {
    let (mut project, paths) = single_clip_project(
        &format!("prj_{label}"),
        &fx.clip_a,
        0,
        1_000_000,
        canvas(width, height),
    );
    project.tracks[0].clips[0].reframe = Some(reframe(0.5, 0.5));
    let mut options = no_hw_options();
    options.captions = Some("none".to_string());
    render_spec(
        &format!("job-{label}"),
        project,
        paths,
        &dir.join(format!("{label}.mp4")),
        &dir.join(format!("tmp-{label}")),
        "final",
        options,
    )
}

#[test]
#[cfg_attr(
    not(pinned_engine),
    ignore = "needs the operator-supplied pinned FFmpeg n9.1 (media/upstream.lock.json hashes; not redistributed); set HUTCH_FFMPEG_BIN/HUTCH_FFPROBE_BIN to that build and run with --ignored"
)]
fn vertical_and_square_reframe_renders_exact_canvas() {
    let dir = TempDir::new("reframe");
    let fx = fixtures(&dir.path);
    let cap = capabilities(false);
    for (label, width, height) in [("vertical", 180, 320), ("square", 240, 240)] {
        let spec = reframe_spec(&dir, &fx, label, width, height);
        let (outcome, _) = run_spec(&spec, &cap);
        assert_eq!(outcome.state, "completed", "{label}: {outcome:?}");
        let video = probe_fixture(&dir.join(format!("{label}.mp4")))
            .video
            .unwrap();
        assert_eq!((video.width, video.height), (width, height), "{label}");
    }
}

fn polished_project(
    fx: &support::Fixtures,
    dir: &std::path::Path,
) -> (hutch_media::project::Project, BTreeMap<String, String>) {
    let (assets, paths) = two_assets(dir, fx);
    let project = project(
        "prj_proxy",
        canvas(320, 180),
        assets,
        vec![video_track(
            "v1",
            vec![
                clip("clip_a", "a1", 0, 1_000_000, 0),
                clip("clip_b", "a2", 0, 1_000_000, 1_000_000),
            ],
        )],
    );
    (project, paths)
}

#[test]
#[cfg_attr(
    not(pinned_engine),
    ignore = "needs the operator-supplied pinned FFmpeg n9.1 (media/upstream.lock.json hashes; not redistributed); set HUTCH_FFMPEG_BIN/HUTCH_FFPROBE_BIN to that build and run with --ignored"
)]
fn proxy_and_preview_downscale_below_final() {
    let dir = TempDir::new("proxy");
    let fx = fixtures(&dir.path);
    let cap = capabilities(false);
    let (project, paths) = polished_project(&fx, &dir.path);
    let mut final_options = no_hw_options();
    final_options.captions = Some("none".to_string());
    let final_output = dir.join("final.mp4");
    let final_spec = render_spec(
        "job-final",
        project.clone(),
        paths.clone(),
        &final_output,
        &dir.join("tmp-final"),
        "final",
        final_options,
    );
    assert_eq!(run_spec(&final_spec, &cap).0.state, "completed");
    for kind in ["proxy", "preview"] {
        let mut options = no_hw_options();
        options.preview_max_width = Some(160);
        let output = dir.join(format!("{kind}.mp4"));
        let spec = render_spec(
            &format!("job-{kind}"),
            project.clone(),
            paths.clone(),
            &output,
            &dir.join(format!("tmp-{kind}")),
            kind,
            options,
        );
        let (outcome, _) = run_spec(&spec, &cap);
        assert_eq!(outcome.state, "completed", "{kind}: {outcome:?}");
        let video = probe_fixture(&output).video.unwrap();
        assert_eq!((video.width, video.height), (160, 90), "{kind}");
        assert!(fs::metadata(&output).unwrap().len() < fs::metadata(&final_output).unwrap().len());
    }
}

#[test]
fn thumbnail_extracts_png_and_jpg() {
    let dir = TempDir::new("thumb-ok");
    let fx = fixtures(&dir.path);
    for name in ["frame.png", "frame.jpg"] {
        let output = dir.join(name);
        let result = thumbnail::thumbnail(
            &ffmpeg(),
            &ffprobe(),
            &ThumbnailRequest {
                path: fx.clip_a.to_string_lossy().to_string(),
                at_us: 500_000,
                output_path: output.to_string_lossy().to_string(),
            },
        )
        .expect("thumbnail");
        assert!(result.size_bytes > 200);
        assert_eq!(result.width, Some(320));
        assert!(output.is_file(), "{name}");
    }
}

#[test]
fn thumbnail_rejects_existing_output_and_beyond_duration() {
    let dir = TempDir::new("thumb-bad");
    let fx = fixtures(&dir.path);
    let existing = dir.join("frame.png");
    fs::write(&existing, b"keep").unwrap();
    let error = thumbnail::thumbnail(
        &ffmpeg(),
        &ffprobe(),
        &ThumbnailRequest {
            path: fx.clip_a.to_string_lossy().to_string(),
            at_us: 500_000,
            output_path: existing.to_string_lossy().to_string(),
        },
    )
    .expect_err("existing");
    assert_eq!(error.code, "output_exists");
    let error = thumbnail::thumbnail(
        &ffmpeg(),
        &ffprobe(),
        &ThumbnailRequest {
            path: fx.clip_a.to_string_lossy().to_string(),
            at_us: 9_000_000,
            output_path: dir.join("late.png").to_string_lossy().to_string(),
        },
    )
    .expect_err("late");
    assert_eq!(error.code, "invalid_thumbnail_request");
}

#[test]
#[cfg_attr(
    not(pinned_engine),
    ignore = "needs the operator-supplied pinned FFmpeg n9.1 (media/upstream.lock.json hashes; not redistributed); set HUTCH_FFMPEG_BIN/HUTCH_FFPROBE_BIN to that build and run with --ignored"
)]
fn build_plan_rejects_bad_extension_source_overwrite_and_dir() {
    let dir = TempDir::new("spec-bad");
    let fx = fixtures(&dir.path);
    let cap = capabilities(false);
    let (project, paths) =
        single_clip_project("prj_bad", &fx.clip_a, 0, 1_000_000, canvas(320, 180));
    let cases = [
        (dir.join("out.mkv"), "invalid_render_spec"),
        (fx.clip_a.clone(), "output_overwrites_source"),
        (dir.join("missing/out.mp4"), "output_dir_missing"),
    ];
    for (output, expected) in cases {
        let spec = render_spec(
            "job-bad",
            project.clone(),
            paths.clone(),
            &output,
            &dir.join("tmp-bad"),
            "final",
            no_hw_options(),
        );
        let error =
            build_plan(&spec, &ffprobe(), &cap, CompileControls::default()).expect_err("bad");
        assert_eq!(error.code, expected, "{output:?}");
    }
}

#[test]
#[cfg_attr(
    not(pinned_engine),
    ignore = "needs the operator-supplied pinned FFmpeg n9.1 (media/upstream.lock.json hashes; not redistributed); set HUTCH_FFMPEG_BIN/HUTCH_FFPROBE_BIN to that build and run with --ignored"
)]
fn hardware_auto_falls_back_to_verified_cpu_output() {
    let dir = TempDir::new("fallback");
    let fx = fixtures(&dir.path);
    let cap = capabilities(false);
    let (project, paths) =
        single_clip_project("prj_hw", &fx.clip_a, 0, 1_000_000, canvas(320, 180));
    let options = RenderOptions {
        hw: "auto".to_string(),
        captions: Some("none".to_string()),
        ..RenderOptions::default()
    };
    let output = dir.join("auto.mp4");
    let spec = render_spec(
        "job-hw",
        project,
        paths,
        &output,
        &dir.join("tmp-hw"),
        "final",
        options,
    );
    let (outcome, _) = run_spec(&spec, &cap);
    assert_eq!(outcome.state, "completed", "{outcome:?}");
    assert!(
        outcome
            .verification
            .as_ref()
            .is_some_and(|report| report.ok)
    );
    if !cap.encoders.iter().any(|name| name == "h264_nvenc") {
        assert!(outcome.fallbacks.is_empty());
    }
}
