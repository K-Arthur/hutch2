//! FCPXML v1.10 exporter for DaVinci Resolve and Final Cut Pro.

use std::collections::BTreeMap;

use crate::project::{Clip, Marker, Project, Track};

use super::xml::{escape_attr, file_url, parse_fps_rational, us_to_fcpxml_time};

pub fn export_fcpxml(project: &Project, asset_paths: &BTreeMap<String, String>) -> String {
    let (fps_num, fps_den) = parse_fps_rational(&project.canvas.fps);
    let total_us = project.duration_us();
    let frame_dur = format!("{fps_den}/{fps_num}s");
    let name = project.name.as_deref().unwrap_or(&project.project_id);
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<!DOCTYPE fcpxml>\n<fcpxml version=\"1.10\">\n  <resources>\n");
    out.push_str(&format!(
        "    <format id=\"r1\" name=\"FFVideoFormat{}p\" frameDuration=\"{frame_dur}\" width=\"{}\" height=\"{}\"/>\n",
        project.canvas.height, project.canvas.width, project.canvas.height
    ));
    let asset_ids = write_assets(&mut out, project, asset_paths, fps_num, fps_den);
    out.push_str("  </resources>\n  <library>\n");
    out.push_str(&format!(
        "    <event name=\"{}\">\n      <project name=\"{}\">\n",
        escape_attr(name),
        escape_attr(name)
    ));
    out.push_str(&format!(
        "        <sequence format=\"r1\" duration=\"{}\" tcStart=\"0s\" tcFormat=\"NDF\">\n          <spine>\n",
        us_to_fcpxml_time(total_us, fps_num, fps_den)
    ));
    write_spine(&mut out, project, &asset_ids, fps_num, fps_den);
    out.push_str("          </spine>\n        </sequence>\n      </project>\n    </event>\n  </library>\n</fcpxml>\n");
    out
}

fn write_assets(
    out: &mut String,
    project: &Project,
    asset_paths: &BTreeMap<String, String>,
    fps_num: u64,
    fps_den: u64,
) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for (idx, (id, asset)) in project.assets.iter().enumerate() {
        let rid = format!("r{}", idx + 2);
        let path = asset_paths
            .get(id)
            .map(String::as_str)
            .unwrap_or(&asset.path);
        let has_video = if asset.kind == "video" { "1" } else { "0" };
        let has_audio = if asset.kind == "audio" || asset.has_audio() {
            "1"
        } else {
            "0"
        };
        let dur = us_to_fcpxml_time(asset.duration_us, fps_num, fps_den);
        let fmt_attr = if asset.kind == "video" {
            " format=\"r1\""
        } else {
            ""
        };
        out.push_str(&format!(
            "    <asset id=\"{rid}\" name=\"{}\" src=\"{}\" start=\"0s\" duration=\"{dur}\" hasVideo=\"{has_video}\" hasAudio=\"{has_audio}\"{fmt_attr}/>\n",
            escape_attr(id),
            escape_attr(&file_url(path))
        ));
        map.insert(id.clone(), rid);
    }
    map
}

fn write_spine(
    out: &mut String,
    project: &Project,
    asset_ids: &BTreeMap<String, String>,
    fps_num: u64,
    fps_den: u64,
) {
    let vtracks = project.video_tracks();
    let Some((_, base)) = vtracks.first() else {
        return;
    };
    let mut clips: Vec<&Clip> = base.clips.iter().collect();
    clips.sort_by_key(|c| c.timeline_in_us);
    let mut attached_done = false;
    let mut cursor = 0u64;
    for clip in clips {
        if clip.timeline_in_us > cursor {
            let gap = clip.timeline_in_us - cursor;
            out.push_str(&format!(
                "            <gap name=\"Gap\" offset=\"{}\" duration=\"{}\" start=\"0s\"/>\n",
                us_to_fcpxml_time(cursor, fps_num, fps_den),
                us_to_fcpxml_time(gap, fps_num, fps_den)
            ));
            cursor = clip.timeline_in_us;
        }
        let rid = asset_ids
            .get(&clip.asset)
            .map(String::as_str)
            .unwrap_or("r2");
        let off = us_to_fcpxml_time(clip.timeline_in_us, fps_num, fps_den);
        let start = us_to_fcpxml_time(clip.source_in_us, fps_num, fps_den);
        let dur = us_to_fcpxml_time(clip.source_duration_us(), fps_num, fps_den);
        let asset = project.assets.get(&clip.asset);
        out.push_str(&format!(
            "            <asset-clip ref=\"{rid}\" name=\"{}\" offset=\"{off}\" start=\"{start}\" duration=\"{dur}\">\n",
            escape_attr(&clip.id)
        ));
        write_transform(out, clip, fps_num, fps_den);
        if !attached_done {
            attached_done = true;
            write_markers(out, &project.markers, clip, fps_num, fps_den);
            write_connected_tracks(out, project, asset_ids, clip, fps_num, fps_den);
        }
        let _ = asset;
        out.push_str("            </asset-clip>\n");
        cursor = cursor.max(clip.timeline_out_us());
    }
}

fn write_transform(out: &mut String, clip: &Clip, fps_num: u64, fps_den: u64) {
    let Some(reframe) = &clip.reframe else {
        return;
    };
    if !reframe.has_zoom_or_keyframes() {
        return;
    }
    let scale = reframe.zoom.unwrap_or(1.0);
    let (fx, fy) = clip.focus();
    let px = (0.5 - fx) * 100.0;
    let py = (0.5 - fy) * 100.0;
    out.push_str(&format!(
        "              <adjust-transform scale=\"{scale:.3} {scale:.3}\" position=\"{px:.2} {py:.2}\">\n"
    ));
    if let Some(frames) = reframe.keyframes.as_deref()
        && !frames.is_empty()
    {
        out.push_str(
            "                <param name=\"scale\">\n                  <keyframeAnimation>\n",
        );
        for kf in frames {
            let t = us_to_fcpxml_time(kf.at_us, fps_num, fps_den);
            out.push_str(&format!(
                "                    <keyframe time=\"{t}\" value=\"{:.3} {:.3}\"/>\n",
                kf.zoom, kf.zoom
            ));
        }
        out.push_str("                  </keyframeAnimation>\n                </param>\n");
        out.push_str(
            "                <param name=\"position\">\n                  <keyframeAnimation>\n",
        );
        for kf in frames {
            let t = us_to_fcpxml_time(kf.at_us, fps_num, fps_den);
            let kpx = (0.5 - kf.focus_x) * 100.0;
            let kpy = (0.5 - kf.focus_y) * 100.0;
            out.push_str(&format!(
                "                    <keyframe time=\"{t}\" value=\"{kpx:.2} {kpy:.2}\"/>\n"
            ));
        }
        out.push_str("                  </keyframeAnimation>\n                </param>\n");
    }
    out.push_str("              </adjust-transform>\n");
}

fn write_markers(out: &mut String, markers: &[Marker], anchor: &Clip, fps_num: u64, fps_den: u64) {
    for marker in markers {
        let local_us = marker
            .at_us
            .saturating_sub(anchor.timeline_in_us)
            .saturating_add(anchor.source_in_us);
        let start = us_to_fcpxml_time(local_us, fps_num, fps_den);
        out.push_str(&format!(
            "              <chapter-marker start=\"{start}\" duration=\"1/{fps_num}s\" value=\"{}\" posterOffset=\"0s\"/>\n",
            escape_attr(&marker.label)
        ));
    }
}

fn write_connected_tracks(
    out: &mut String,
    project: &Project,
    asset_ids: &BTreeMap<String, String>,
    anchor: &Clip,
    fps_num: u64,
    fps_den: u64,
) {
    let mut v_lane = 1i32;
    for (idx, track) in project.video_tracks() {
        if idx == 0 {
            continue;
        }
        for clip in &track.clips {
            write_connected_clip(
                out, clip, asset_ids, track, v_lane, anchor, fps_num, fps_den,
            );
        }
        v_lane += 1;
    }
    let mut a_lane = -1i32;
    for track in project.audio_tracks() {
        for clip in &track.clips {
            write_connected_clip(
                out, clip, asset_ids, track, a_lane, anchor, fps_num, fps_den,
            );
        }
        a_lane -= 1;
    }
}

#[allow(clippy::too_many_arguments)]
fn write_connected_clip(
    out: &mut String,
    clip: &Clip,
    asset_ids: &BTreeMap<String, String>,
    track: &Track,
    lane: i32,
    anchor: &Clip,
    fps_num: u64,
    fps_den: u64,
) {
    let rid = asset_ids
        .get(&clip.asset)
        .map(String::as_str)
        .unwrap_or("r2");
    let offset_us = clip
        .timeline_in_us
        .saturating_sub(anchor.timeline_in_us)
        .saturating_add(anchor.source_in_us);
    let role = if track.kind == "audio" {
        match track.role.as_deref() {
            Some("music") => " role=\"music\"",
            _ => " role=\"dialogue\"",
        }
    } else {
        ""
    };
    out.push_str(&format!(
        "              <asset-clip ref=\"{rid}\" lane=\"{lane}\" offset=\"{}\" name=\"{}\" start=\"{}\" duration=\"{}\"{role}/>\n",
        us_to_fcpxml_time(offset_us, fps_num, fps_den),
        escape_attr(&clip.id),
        us_to_fcpxml_time(clip.source_in_us, fps_num, fps_den),
        us_to_fcpxml_time(clip.source_duration_us(), fps_num, fps_den)
    ));
}
