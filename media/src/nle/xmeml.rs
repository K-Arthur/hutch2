//! FCP7 `xmeml` v4 exporter for Adobe Premiere Pro and DaVinci Resolve.

use std::collections::{BTreeMap, BTreeSet};

use crate::project::{Asset, Clip, Project, Track};

use super::xml::{escape_attr, escape_text, file_url, parse_fps_rational, us_to_frames};

pub fn export_xmeml(project: &Project, asset_paths: &BTreeMap<String, String>) -> String {
    let (fps_num, fps_den) = parse_fps_rational(&project.canvas.fps);
    let timebase = ((fps_num as f64 / fps_den as f64).round() as u64).max(1);
    let ntsc = if fps_den == 1001 { "TRUE" } else { "FALSE" };
    let total_frames = us_to_frames(project.duration_us(), fps_num, fps_den);
    let name = project.name.as_deref().unwrap_or(&project.project_id);
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<!DOCTYPE xmeml>\n<xmeml version=\"4\">\n");
    out.push_str(&format!(
        "  <sequence id=\"{}\">\n    <name>{}</name>\n    <duration>{total_frames}</duration>\n",
        escape_attr(&project.project_id),
        escape_text(name)
    ));
    out.push_str(&format!(
        "    <rate><timebase>{timebase}</timebase><ntsc>{ntsc}</ntsc></rate>\n"
    ));
    out.push_str("    <media>\n      <video>\n");
    out.push_str(&format!(
        "        <format><samplecharacteristics><width>{}</width><height>{}</height><rate><timebase>{timebase}</timebase><ntsc>{ntsc}</ntsc></rate></samplecharacteristics></format>\n",
        project.canvas.width, project.canvas.height
    ));
    let mut defined_files = BTreeSet::new();
    for (_, track) in project.video_tracks() {
        write_video_track(
            &mut out,
            project,
            track,
            asset_paths,
            &mut defined_files,
            fps_num,
            fps_den,
            timebase,
            ntsc,
        );
    }
    out.push_str("      </video>\n      <audio>\n");
    for track in project.audio_tracks() {
        write_audio_track(
            &mut out,
            project,
            track,
            asset_paths,
            &mut defined_files,
            fps_num,
            fps_den,
            timebase,
            ntsc,
        );
    }
    out.push_str("      </audio>\n    </media>\n");
    write_sequence_markers(&mut out, project, fps_num, fps_den);
    out.push_str("  </sequence>\n</xmeml>\n");
    out
}

#[allow(clippy::too_many_arguments)]
fn write_video_track(
    out: &mut String,
    project: &Project,
    track: &Track,
    asset_paths: &BTreeMap<String, String>,
    defined_files: &mut BTreeSet<String>,
    fps_num: u64,
    fps_den: u64,
    timebase: u64,
    ntsc: &str,
) {
    out.push_str("        <track>\n");
    let mut clips: Vec<&Clip> = track.clips.iter().collect();
    clips.sort_by_key(|c| c.timeline_in_us);
    for clip in clips {
        let Some(asset) = project.assets.get(&clip.asset) else {
            continue;
        };
        let start = us_to_frames(clip.timeline_in_us, fps_num, fps_den);
        let end = us_to_frames(clip.timeline_out_us(), fps_num, fps_den);
        let src_in = us_to_frames(clip.source_in_us, fps_num, fps_den);
        let src_out = us_to_frames(clip.source_out_us, fps_num, fps_den);
        let dur = us_to_frames(asset.duration_us, fps_num, fps_den);
        out.push_str(&format!(
            "          <clipitem id=\"{}\">\n            <name>{}</name>\n            <duration>{dur}</duration>\n            <rate><timebase>{timebase}</timebase><ntsc>{ntsc}</ntsc></rate>\n            <start>{start}</start>\n            <end>{end}</end>\n            <in>{src_in}</in>\n            <out>{src_out}</out>\n",
            escape_attr(&clip.id),
            escape_text(&clip.id)
        ));
        write_file_ref(
            out,
            &clip.asset,
            asset,
            asset_paths,
            defined_files,
            dur,
            timebase,
            ntsc,
        );
        write_motion_filter(out, clip, fps_num, fps_den);
        out.push_str("          </clipitem>\n");
    }
    out.push_str("        </track>\n");
}

#[allow(clippy::too_many_arguments)]
fn write_audio_track(
    out: &mut String,
    project: &Project,
    track: &Track,
    asset_paths: &BTreeMap<String, String>,
    defined_files: &mut BTreeSet<String>,
    fps_num: u64,
    fps_den: u64,
    timebase: u64,
    ntsc: &str,
) {
    out.push_str("        <track>\n");
    let mut clips: Vec<&Clip> = track.clips.iter().collect();
    clips.sort_by_key(|c| c.timeline_in_us);
    for clip in clips {
        let Some(asset) = project.assets.get(&clip.asset) else {
            continue;
        };
        let start = us_to_frames(clip.timeline_in_us, fps_num, fps_den);
        let end = us_to_frames(clip.timeline_out_us(), fps_num, fps_den);
        let src_in = us_to_frames(clip.source_in_us, fps_num, fps_den);
        let src_out = us_to_frames(clip.source_out_us, fps_num, fps_den);
        let dur = us_to_frames(asset.duration_us, fps_num, fps_den);
        out.push_str(&format!(
            "          <clipitem id=\"{}\">\n            <name>{}</name>\n            <duration>{dur}</duration>\n            <rate><timebase>{timebase}</timebase><ntsc>{ntsc}</ntsc></rate>\n            <start>{start}</start>\n            <end>{end}</end>\n            <in>{src_in}</in>\n            <out>{src_out}</out>\n",
            escape_attr(&clip.id),
            escape_text(&clip.id)
        ));
        write_file_ref(
            out,
            &clip.asset,
            asset,
            asset_paths,
            defined_files,
            dur,
            timebase,
            ntsc,
        );
        out.push_str("          </clipitem>\n");
    }
    out.push_str("        </track>\n");
}

#[allow(clippy::too_many_arguments)]
fn write_file_ref(
    out: &mut String,
    asset_id: &str,
    asset: &Asset,
    asset_paths: &BTreeMap<String, String>,
    defined_files: &mut BTreeSet<String>,
    dur_frames: u64,
    timebase: u64,
    ntsc: &str,
) {
    let fid = format!("file-{}", escape_attr(asset_id));
    if !defined_files.insert(asset_id.to_string()) {
        out.push_str(&format!("            <file id=\"{fid}\"/>\n"));
        return;
    }
    let path = asset_paths
        .get(asset_id)
        .map(String::as_str)
        .unwrap_or(&asset.path);
    out.push_str(&format!(
        "            <file id=\"{fid}\">\n              <name>{}</name>\n              <pathurl>{}</pathurl>\n              <rate><timebase>{timebase}</timebase><ntsc>{ntsc}</ntsc></rate>\n              <duration>{dur_frames}</duration>\n            </file>\n",
        escape_text(asset_id),
        escape_text(&file_url(path))
    ));
}

fn write_motion_filter(out: &mut String, clip: &Clip, fps_num: u64, fps_den: u64) {
    let Some(reframe) = &clip.reframe else {
        return;
    };
    if !reframe.has_zoom_or_keyframes() {
        return;
    }
    let scale_pct = reframe.zoom.unwrap_or(1.0) * 100.0;
    out.push_str("            <filter>\n              <effect>\n                <name>Basic Motion</name>\n                <effectid>basic</effectid>\n                <parameter>\n                  <parameterid>scale</parameterid>\n                  <name>Scale</name>\n                  <value>");
    out.push_str(&format!("{scale_pct:.2}</value>\n"));
    if let Some(frames) = reframe.keyframes.as_deref() {
        for kf in frames {
            let when = us_to_frames(kf.at_us, fps_num, fps_den);
            out.push_str(&format!(
                "                  <keyframe><when>{when}</when><value>{:.2}</value></keyframe>\n",
                kf.zoom * 100.0
            ));
        }
    }
    out.push_str("                </parameter>\n              </effect>\n            </filter>\n");
}

fn write_sequence_markers(out: &mut String, project: &Project, fps_num: u64, fps_den: u64) {
    for marker in &project.markers {
        let frame = us_to_frames(marker.at_us, fps_num, fps_den);
        out.push_str(&format!(
            "    <marker>\n      <name>{}</name>\n      <comment>chapter</comment>\n      <in>{frame}</in>\n      <out>{frame}</out>\n    </marker>\n",
            escape_text(&marker.label)
        ));
    }
}
