//! Integration tests for Creator Mode Upgrade B in `hutch-media`:
//! VFR→CFR normalization, multi-cam audio sync, script-to-take matching, and
//! lossless NLE interchange export (FCPXML, Premiere XMEML, OTIO, cut_report).

#[path = "support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hutch_media::captions::Word;
use hutch_media::nle::{NleExportRequest, export_nle};
use hutch_media::normalize::{NormalizeVfrRequest, normalize_vfr};
use hutch_media::pin;
use hutch_media::probe;
use hutch_media::proc::sha256_file;
use hutch_media::project::{Asset, Canvas, Clip, Marker, Project, Reframe, ReframeKeyframe, Track};
use hutch_media::script_match::{ScriptMatchRequest, TakeInput, match_script};
use hutch_media::sync::{SyncMulticamRequest, sync_multicam};

fn make_vfr_fixture(dir: &Path) -> PathBuf {
    let seg1 = dir.join("seg1.mp4");
    let seg2 = dir.join("seg2.mp4");
    let list = dir.join("list.txt");
    let out = dir.join("vfr_source.mp4");
    make_rate_seg(&seg1, "15");
    make_rate_seg(&seg2, "30");
    std::fs::write(
        &list,
        format!("file '{}'\nfile '{}'\n", seg1.display(), seg2.display()),
    )
    .expect("concat list");
    run_ff(&[
        "-f",
        "concat",
        "-safe",
        "0",
        "-i",
        list.to_str().unwrap(),
        "-c",
        "copy",
        out.to_str().unwrap(),
    ]);
    out
}

fn make_rate_seg(path: &Path, fps: &str) {
    let src = format!("testsrc2=size=160x90:rate={fps}:duration=1");
    run_ff(&[
        "-f",
        "lavfi",
        "-i",
        &src,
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
        "yuv420p",
        "-c:a",
        "aac",
        "-b:a",
        "64k",
        "-shortest",
        path.to_str().unwrap(),
    ]);
}

fn make_burst_pair(dir: &Path, offset_ms: u64) -> (PathBuf, PathBuf) {
    let ref_path = dir.join("cam_a.mp4");
    let tgt_path = dir.join("cam_b.mp4");
    let delay_ref = 1_000u64;
    let delay_tgt = delay_ref - offset_ms;
    make_burst_clip(&ref_path, delay_ref, 3);
    make_burst_clip(&tgt_path, delay_tgt, 3);
    (ref_path, tgt_path)
}

fn make_burst_clip(path: &Path, burst_at_ms: u64, total_s: u64) {
    let filter = format!(
        "aevalsrc='if(between(t,{:.3},{:.3}),0.8*sin(2*PI*(600+2400*(t-{:.3}))*t),0.005*sin(2*PI*120*t))':s=48000:d={total_s}",
        burst_at_ms as f64 / 1000.0,
        (burst_at_ms + 300) as f64 / 1000.0,
        burst_at_ms as f64 / 1000.0
    );
    let vsrc = format!("color=c=gray:size=160x90:rate=30:duration={total_s}");
    run_ff(&[
        "-f",
        "lavfi",
        "-i",
        &vsrc,
        "-f",
        "lavfi",
        "-i",
        &filter,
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
        path.to_str().unwrap(),
    ]);
}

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

#[test]
fn vfr_normalization_creates_cfr_without_mutating_source() {
    let dir = support::TempDir::new("upgrade-b-vfr");
    let src = make_vfr_fixture(&dir.path);
    let out = dir.path.join("normalized_cfr.mp4");
    let hash_before = sha256_file(&src).expect("sha before");
    let ffmpeg = support::ffmpeg();
    let ffprobe = support::ffprobe();
    let cap = pin::inspect_engine(&ffmpeg, &ffprobe, true).expect("cap");
    let req = NormalizeVfrRequest {
        path: src.display().to_string(),
        output_path: out.display().to_string(),
        target_fps: Some("30/1".to_string()),
        hw: Some("cpu".to_string()),
        force: Some(true),
    };
    let report = normalize_vfr(&ffmpeg, &ffprobe, &cap, &req).expect("normalize");
    assert!(report.normalized);
    assert!(!report.normalized_vfr);
    let after_probe = probe::probe(&ffprobe, &out).expect("probe out");
    assert!(!after_probe.vfr, "normalized file must be CFR");
    assert!(!probe::detect_packet_vfr(&ffprobe, &out).unwrap_or(false));
    assert_eq!(sha256_file(&src).expect("sha after"), hash_before);
    let overwrite = NormalizeVfrRequest {
        path: src.display().to_string(),
        output_path: src.display().to_string(),
        target_fps: Some("30/1".to_string()),
        hw: Some("cpu".to_string()),
        force: Some(true),
    };
    let err = normalize_vfr(&ffmpeg, &ffprobe, &cap, &overwrite).expect_err("refuse overwrite");
    assert_eq!(err.code, "output_overwrites_source");
}

#[test]
fn multicam_audio_sync_recovers_injected_offset() {
    let dir = support::TempDir::new("upgrade-b-sync");
    let (cam_a, cam_b) = make_burst_pair(&dir.path, 400);
    let hash_a = sha256_file(&cam_a).expect("sha a");
    let hash_b = sha256_file(&cam_b).expect("sha b");
    let req = SyncMulticamRequest {
        reference_path: cam_a.display().to_string(),
        targets: vec![cam_b.display().to_string()],
        max_offset_ms: Some(2_000),
        max_window_s: Some(10),
    };
    let report = sync_multicam(&support::ffmpeg(), &req).expect("sync");
    let aligned = &report.alignments[0];
    let diff = (aligned.offset_ms - 400.0).abs();
    assert!(
        diff < 30.0,
        "expected ~400ms offset, got {}ms ({aligned:?})",
        aligned.offset_ms
    );
    assert!(aligned.confidence > 0.4, "{aligned:?}");
    assert_eq!(aligned.suggested_timeline_in_us, aligned.offset_us as u64);
    assert_eq!(sha256_file(&cam_a).expect("sha a after"), hash_a);
    assert_eq!(sha256_file(&cam_b).expect("sha b after"), hash_b);
}

#[test]
fn script_to_take_matching_selects_cleanest_retake() {
    let w = |text: &str, s: u64, e: u64| Word {
        text: text.to_string(),
        start_us: s,
        end_us: e,
    };
    let take_flub = TakeInput {
        asset_id: "take_1".to_string(),
        path: Some("raw/take1.mp4".to_string()),
        words: vec![
            w("Welcome", 0, 300_000),
            w("um", 350_000, 500_000),
            w("to", 550_000, 700_000),
            w("uh", 1_000_000, 1_150_000),
            w("Hutch", 1_200_000, 1_450_000),
        ],
    };
    let take_clean = TakeInput {
        asset_id: "take_2".to_string(),
        path: Some("raw/take2.mp4".to_string()),
        words: vec![
            w("Welcome", 0, 280_000),
            w("to", 300_000, 450_000),
            w("Hutch", 470_000, 700_000),
            w("Studio", 720_000, 1_000_000),
        ],
    };
    let req = ScriptMatchRequest {
        script: Some("[Smile]\nWelcome to Hutch Studio.\n".to_string()),
        script_lines: None,
        takes: vec![take_flub, take_clean],
        min_score: Some(0.5),
    };
    let report = match_script(&req).expect("match");
    assert!(report.non_destructive);
    assert_eq!(report.selected_takes.len(), 1);
    assert_eq!(report.selected_takes[0].asset_id, "take_2");
    assert_eq!(report.rejected_takes.len(), 1);
    assert_eq!(report.rejected_takes[0].asset_id, "take_1");
}

fn sample_nle_asset() -> Asset {
    Asset {
        kind: "video".to_string(),
        path: "raw/cam_a.mp4".to_string(),
        sha256: None,
        duration_us: 10_000_000,
        codecs: vec!["h264".to_string(), "aac".to_string()],
        width: Some(1920),
        height: Some(1080),
        has_audio: Some(true),
        fps: Some("30/1".to_string()),
        vfr: Some(false),
        hdr: None,
        pix_fmt: None,
        provenance: None,
    }
}

fn sample_nle_clip() -> Clip {
    Clip {
        id: "clip_1".to_string(),
        asset: "a1".to_string(),
        source_in_us: 0,
        source_out_us: 6_000_000,
        timeline_in_us: 0,
        speed: None,
        reframe: Some(Reframe {
            mode: "center".to_string(),
            focus_x: Some(0.5),
            focus_y: Some(0.45),
            zoom: Some(1.15),
            keyframes: Some(vec![ReframeKeyframe {
                at_us: 2_000_000,
                focus_x: 0.5,
                focus_y: 0.45,
                zoom: 1.15,
            }]),
        }),
        overlay: None,
        gain_db: None,
        loudness_target_lufs: None,
        synthetic_media: None,
        provenance: None,
    }
}

fn sample_nle_project() -> (Project, BTreeMap<String, String>) {
    let mut assets = BTreeMap::new();
    assets.insert("a1".to_string(), sample_nle_asset());
    let project = Project {
        schema_version: "1.0.0".to_string(),
        project_id: "prj_nle".to_string(),
        name: Some("Demo & Edit".to_string()),
        revision: 1,
        canvas: Canvas {
            width: 1920,
            height: 1080,
            fps: "30/1".to_string(),
            color: None,
        },
        assets,
        tracks: vec![Track {
            id: "v1".to_string(),
            kind: "video".to_string(),
            role: None,
            duck: false,
            clips: vec![sample_nle_clip()],
            cues: Vec::new(),
            burn: None,
        }],
        markers: vec![
            Marker {
                at_us: 0,
                label: "Intro".to_string(),
            },
            Marker {
                at_us: 3_000_000,
                label: "Key Point".to_string(),
            },
        ],
        outputs: Vec::new(),
        metadata: BTreeMap::new(),
    };
    let mut paths = BTreeMap::new();
    paths.insert("a1".to_string(), "/media/raw/cam_a.mp4".to_string());
    (project, paths)
}

#[test]
fn nle_export_emits_fcpxml_xmeml_otio_and_cut_report() {
    let dir = support::TempDir::new("upgrade-b-nle");
    let (project, asset_paths) = sample_nle_project();
    let req = NleExportRequest {
        project,
        asset_paths,
        formats: vec![
            "fcpxml".to_string(),
            "xmeml".to_string(),
            "otio".to_string(),
        ],
        output_dir: Some(dir.path.display().to_string()),
        edit_plan: None,
        qc_report: None,
    };
    let report = export_nle(&req).expect("export");
    let fcpxml = std::fs::read_to_string(&report.files["fcpxml"]).expect("fcpxml");
    assert!(fcpxml.contains("<fcpxml version=\"1.10\">"));
    assert!(fcpxml.contains("<chapter-marker"));
    assert!(fcpxml.contains("Demo &amp; Edit"));
    assert!(fcpxml.contains("<adjust-transform"));
    let xmeml = std::fs::read_to_string(&report.files["xmeml"]).expect("xmeml");
    assert!(xmeml.contains("<xmeml version=\"4\">"));
    assert!(xmeml.contains("<name>Basic Motion</name>"));
    assert!(xmeml.contains("<marker>"));
    let otio_text = std::fs::read_to_string(&report.files["otio"]).expect("otio");
    let otio: serde_json::Value = serde_json::from_str(&otio_text).expect("otio json");
    assert_eq!(otio["tracks"]["markers"].as_array().unwrap().len(), 2);
    assert_eq!(
        otio["tracks"]["children"][0]["children"][0]["effects"][0]["effect_name"],
        "Transform"
    );
    assert!(report.cut_report_md.contains("## Chapter Markers"));
    assert!(report.cut_report_md.contains("Punch-in zoom"));
}
