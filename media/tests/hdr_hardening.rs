//! Creator Phase 4 HDR hardening: 10-bit phone HDR footage must be
//! tonemapped to SDR 8-bit `yuv420p` (never stream-copied) before social
//! delivery.

mod support;

use hutch_media::compile::{CompileControls, build_plan};
use hutch_media::probe;

use support::{
    TempDir, canvas, capabilities, ffprobe, no_hw_options, render_spec, single_clip_project,
};

fn make_hdr_10bit(dir: &TempDir) -> std::path::PathBuf {
    let source = dir.join("phone-hdr.mp4");
    let args = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=160x90:rate=30:duration=1",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000:duration=1",
        "-ac",
        "2",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p10le",
        "-x264-params",
        "colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc",
        "-c:a",
        "aac",
        "-b:a",
        "64k",
        "-shortest",
        source.to_str().unwrap(),
    ];
    let owned: Vec<String> = args.iter().map(|arg| (*arg).to_string()).collect();
    support::run_ffmpeg(&owned);
    source
}

#[test]
fn ten_bit_hdr_is_tonemapped_to_8_bit_yuv420p_not_stream_copied() {
    let dir = TempDir::new("hardening-hdr");
    let source = make_hdr_10bit(&dir);
    let report = probe::probe(&ffprobe(), &source).expect("probe HDR");
    let video = report.video.as_ref().expect("video stream");
    assert_eq!(video.pix_fmt.as_deref(), Some("yuv420p10le"));
    assert!(video.hdr, "PQ 10-bit stream must be flagged as HDR");
    let cap = capabilities(true);
    let (project, paths) =
        single_clip_project("prj_hdr", &source, 0, report.duration_us, canvas(160, 90));
    let output = dir.join("hdr-sdr.mp4");
    let spec = render_spec(
        "hdr-plan",
        project,
        paths,
        &output,
        &dir.join("hdr-tmp"),
        "final",
        no_hw_options(),
    );
    let plan = build_plan(&spec, &ffprobe(), &cap, CompileControls::default()).expect("plan");
    assert_eq!(plan.mode, "transcode", "HDR must never be stream-copied");
    let joined = plan.args.join(" ");
    assert!(joined.contains("zscale=t=linear:npl=100"), "{joined}");
    assert!(joined.contains("tonemap=tonemap=hable"), "{joined}");
    let (outcome, _) = support::run_spec(&spec, &cap);
    assert_eq!(outcome.state, "completed", "{outcome:?}");
    let delivered = probe::probe(&ffprobe(), &output).expect("probe output");
    let video = delivered.video.as_ref().expect("video output");
    assert_eq!(video.pix_fmt.as_deref(), Some("yuv420p"));
    assert!(!video.hdr, "delivered stream must be SDR BT.709");
}
