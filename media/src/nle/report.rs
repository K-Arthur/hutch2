//! Human-readable `cut_report.md` summarizing NLE edits, chapter markers, and
//! timestamps worth a quick human glance.

use serde_json::Value;

use crate::project::Project;

use super::xml::{format_timestamp_hms, format_timestamp_ms};

pub fn build_cut_report(
    project: &Project,
    formats: &[String],
    edit_plan: Option<&Value>,
    qc_report: Option<&Value>,
) -> String {
    let title = project.name.as_deref().unwrap_or(&project.project_id);
    let mut lines = vec![
        format!("# Cut Report: {title}"),
        String::new(),
        format!(
            "- **Project:** `{}` (rev {})",
            project.project_id, project.revision
        ),
        format!(
            "- **Canvas:** {}x{} @ {} fps",
            project.canvas.width, project.canvas.height, project.canvas.fps
        ),
        format!(
            "- **Duration:** {}",
            format_timestamp_ms(project.duration_us())
        ),
        format!("- **Exported formats:** {}", formats.join(", ")),
        String::new(),
    ];
    append_chapters(&mut lines, project);
    append_cuts(&mut lines, project);
    append_glance_list(&mut lines, project, edit_plan, qc_report);
    lines.join("\n")
}

fn append_chapters(lines: &mut Vec<String>, project: &Project) {
    lines.push("## Chapter Markers".to_string());
    if project.markers.is_empty() {
        lines.push("_None defined._".to_string());
    } else {
        for marker in &project.markers {
            lines.push(format!(
                "- `{}` {}",
                format_timestamp_hms(marker.at_us),
                marker.label
            ));
        }
    }
    lines.push(String::new());
}

fn append_cuts(lines: &mut Vec<String>, project: &Project) {
    lines.push("## Timeline Cuts".to_string());
    lines.push("| Timestamp | Duration | Track | Clip | Asset | Notes |".to_string());
    lines.push("|---|---|---|---|---|---|".to_string());
    for track in &project.tracks {
        if track.kind == "subtitle" {
            continue;
        }
        let mut clips = track.clips.clone();
        clips.sort_by_key(|c| c.timeline_in_us);
        for clip in clips {
            let mut notes = Vec::new();
            if clip.zoom() > 1.001 {
                notes.push(format!("zoom {:.2}x", clip.zoom()));
            }
            if let Some(reframe) = &clip.reframe
                && reframe.keyframes.as_ref().is_some_and(|k| !k.is_empty())
            {
                notes.push("keyframed".to_string());
            }
            if track.role.as_deref() == Some("music") && track.duck {
                notes.push("ducked".to_string());
            }
            let note = if notes.is_empty() {
                "—".to_string()
            } else {
                notes.join(", ")
            };
            lines.push(format!(
                "| `{}` | {} | `{}` | `{}` | `{}` | {} |",
                format_timestamp_ms(clip.timeline_in_us),
                format_timestamp_ms(clip.source_duration_us()),
                track.id,
                clip.id,
                clip.asset,
                note
            ));
        }
    }
    lines.push(String::new());
}

fn append_glance_list(
    lines: &mut Vec<String>,
    project: &Project,
    edit_plan: Option<&Value>,
    qc_report: Option<&Value>,
) {
    lines.push("## Worth a Quick Human Glance".to_string());
    let mut items = Vec::new();
    collect_track_glances(project, &mut items);
    collect_plan_and_qc_glances(edit_plan, qc_report, &mut items);
    if items.is_empty() {
        lines.push("- No flagged transitions or QC warnings.".to_string());
    } else {
        lines.extend(items);
    }
    lines.push(String::new());
}

fn collect_track_glances(project: &Project, items: &mut Vec<String>) {
    for track in &project.tracks {
        for clip in &track.clips {
            if clip
                .reframe
                .as_ref()
                .is_some_and(|r| r.has_zoom_or_keyframes())
            {
                items.push(format!(
                    "- `{}` — Punch-in zoom ({:.2}x) on `{}`",
                    format_timestamp_ms(clip.timeline_in_us),
                    clip.zoom(),
                    clip.id
                ));
            }
            if track.kind == "video" && track.id != "v1" {
                items.push(format!(
                    "- `{}` — Secondary video/B-roll switch on `{}` (`{}`)",
                    format_timestamp_ms(clip.timeline_in_us),
                    track.id,
                    clip.asset
                ));
            }
        }
    }
}

fn collect_plan_and_qc_glances(
    edit_plan: Option<&Value>,
    qc_report: Option<&Value>,
    items: &mut Vec<String>,
) {
    if let Some(switches) = edit_plan
        .and_then(|p| p.get("angle_switches"))
        .and_then(Value::as_array)
    {
        for sw in switches {
            let at = sw.get("at_us").and_then(Value::as_u64).unwrap_or(0);
            let angle = sw.get("angle").and_then(Value::as_str).unwrap_or("angle");
            items.push(format!(
                "- `{}` — Angle switch to `{angle}`",
                format_timestamp_ms(at)
            ));
        }
    }
    if let Some(findings) = qc_report
        .and_then(|q| q.get("findings"))
        .and_then(Value::as_array)
    {
        for f in findings {
            let at = f.get("at_us").and_then(Value::as_u64).unwrap_or(0);
            let kind = f.get("kind").and_then(Value::as_str).unwrap_or("issue");
            let sev = f.get("severity").and_then(Value::as_str).unwrap_or("warn");
            items.push(format!(
                "- `{}` — QC [{sev}] `{kind}`",
                format_timestamp_ms(at)
            ));
        }
    }
}
