//! Real-FFmpeg integration tests for verified `delivery-check` Self-QC:
//! black frame + contact sheet, loudness violation, A/V sync offset, and
//! safe-zone caption overlap. Ensures original fixtures are never modified.

#[path = "support/mod.rs"]
mod support;

use std::path::{Path, PathBuf};

use hutch_media::captions::Cue;
use hutch_media::proc::sha256_file;
use hutch_media::qc::{QcRequest, run_delivery_check};

fn run_ff(args: &[&str]) {
    let mut owned = vec![
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-y".to_string(),
    ];
    owned.extend(args.iter().map(|s| (*s).to_string()));
    support::run_ffmpeg(&owned);
}

fn make_black_frame_fixture(dir: &Path) -> PathBuf {
    let out = dir.join("with_black.mp4");
    run_ff(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=320x180:rate=30:duration=1",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:size=320x180:rate=30:duration=0.4",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=320x180:rate=30:duration=1",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000:duration=2.4",
        "-filter_complex",
        "[0:v][1:v][2:v]concat=n=3:v=1:a=0[v]",
        "-map",
        "[v]",
        "-map",
        "3:a",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-b:a",
        "96k",
        "-ac",
        "2",
        "-shortest",
        out.to_str().unwrap(),
    ]);
    out
}

fn make_quiet_fixture(dir: &Path) -> PathBuf {
    let out = dir.join("too_quiet.mp4");
    run_ff(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=320x180:rate=30:duration=2",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000:duration=2",
        "-af",
        "volume=-24dB",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-b:a",
        "96k",
        "-ac",
        "2",
        "-shortest",
        out.to_str().unwrap(),
    ]);
    out
}

fn make_sync_offset_fixture(dir: &Path) -> PathBuf {
    let out = dir.join("sync_offset.mp4");
    run_ff(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=320x180:rate=30:duration=2",
        "-itsoffset",
        "0.25",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000:duration=2",
        "-map",
        "0:v",
        "-map",
        "1:a",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-b:a",
        "96k",
        "-ac",
        "2",
        out.to_str().unwrap(),
    ]);
    out
}

fn make_vertical_fixture(dir: &Path) -> PathBuf {
    let out = dir.join("vertical.mp4");
    run_ff(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=navy:size=360x640:rate=30:duration=2",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000:duration=2",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-b:a",
        "96k",
        "-ac",
        "2",
        "-shortest",
        out.to_str().unwrap(),
    ]);
    out
}

fn base_req(path: &Path, evidence: &Path) -> QcRequest {
    QcRequest {
        path: path.display().to_string(),
        target_lufs: -14.0,
        lufs_tolerance_lu: 1.5,
        max_true_peak_dbtp: -1.0,
        max_sync_drift_ms: 40.0,
        reference_path: None,
        safe_zone: None,
        cues: None,
        caption_margin_v: None,
        caption_font_size: None,
        evidence_dir: Some(evidence.display().to_string()),
    }
}

#[test]
fn qc_catches_injected_black_frame_and_writes_contact_sheet() {
    let dir = support::TempDir::new("qc-black");
    let fixture = make_black_frame_fixture(&dir.path);
    let before = sha256_file(&fixture).expect("sha before");
    let ev_dir = dir.path.join("ev");
    let req = base_req(&fixture, &ev_dir);
    let report =
        run_delivery_check(&support::ffmpeg(), &support::ffprobe(), &req).expect("qc black");
    assert!(!report.ready_for_delivery);
    let finding = report
        .findings
        .iter()
        .find(|f| f.kind == "black_frame")
        .expect("black_frame finding");
    let ev = finding.evidence.as_ref().expect("evidence");
    let sheet = Path::new(ev.contact_sheet.as_deref().expect("contact sheet path"));
    assert!(sheet.is_file() && sheet.metadata().unwrap().len() > 100);
    assert!(ev.audio_stats.is_some());
    assert_eq!(sha256_file(&fixture).expect("sha after"), before);
}

#[test]
fn qc_catches_loudness_violation() {
    let dir = support::TempDir::new("qc-loud");
    let fixture = make_quiet_fixture(&dir.path);
    let before = sha256_file(&fixture).expect("sha before");
    let req = base_req(&fixture, &dir.path.join("ev"));
    let report =
        run_delivery_check(&support::ffmpeg(), &support::ffprobe(), &req).expect("qc loud");
    assert!(!report.ok);
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.kind == "loudness_violation"),
        "findings={:?}",
        report.findings
    );
    assert_eq!(sha256_file(&fixture).expect("sha after"), before);
}

#[test]
fn qc_catches_av_sync_offset() {
    let dir = support::TempDir::new("qc-sync");
    let fixture = make_sync_offset_fixture(&dir.path);
    let before = sha256_file(&fixture).expect("sha before");
    let req = base_req(&fixture, &dir.path.join("ev"));
    let report =
        run_delivery_check(&support::ffmpeg(), &support::ffprobe(), &req).expect("qc sync");
    assert!(!report.ok);
    assert!(
        report.findings.iter().any(|f| f.kind == "sync_drift"),
        "findings={:?}",
        report.findings
    );
    assert_eq!(sha256_file(&fixture).expect("sha after"), before);
}

#[test]
fn qc_catches_safe_zone_caption_overlap() {
    let dir = support::TempDir::new("qc-safe");
    let fixture = make_vertical_fixture(&dir.path);
    let mut req = base_req(&fixture, &dir.path.join("ev"));
    req.safe_zone = Some("youtube_short".to_string());
    req.caption_margin_v = Some(24);
    req.cues = Some(vec![Cue {
        id: "c1".to_string(),
        start_us: 100_000,
        end_us: 1_200_000,
        text: "Too low caption".to_string(),
        words: Vec::new(),
    }]);
    let report =
        run_delivery_check(&support::ffmpeg(), &support::ffprobe(), &req).expect("qc safe");
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.kind == "safe_zone_overlap"),
        "findings={:?}",
        report.findings
    );
}
