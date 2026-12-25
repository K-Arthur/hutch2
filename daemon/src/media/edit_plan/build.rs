//! `edit-plan` playbook builder: generates a typed `EditPlan` artifact with
//! selected takes, cut list, angle switches, punch-in zooms, B-roll slots,
//! emphasized caption words, YouTube chapter markers, and proposed 9:16
//! Shorts/Reels/TikTok hooks without mutating the project or rendering.

use crate::json::Json;
use crate::media::style::{self, hard_no};
use crate::media::util::{optional_string, reject_unknown, string_field};
use crate::media::{MediaService, RouteError, project};

use super::store;

const BUILD_FIELDS: &[&str] = &[
    "project_id",
    "style_profile_id",
    "selected_takes",
    "cut_list",
    "angle_switches",
    "zooms_and_punch_ins",
    "b_roll_slots",
    "emphasized_caption_words",
    "chapter_markers",
    "proposed_shorts",
    "words",
];

impl MediaService {
    pub fn edit_plan_create(&self, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(body, BUILD_FIELDS, "edit_plan_create")?;
        let project_id = string_field(body, "project_id", "edit_plan_create")?;
        let doc = project::load_project(&self.app_data, &project_id)?;
        let workspace = self.workspace_root()?;
        let requested_style = optional_string(body, "style_profile_id", "edit_plan_create")?;
        let profile =
            style::load_effective_profile(&self.app_data, &workspace, requested_style.as_deref());
        let mut plan = assemble_plan(&project_id, &doc, body, profile.as_ref(), requested_style);
        let audit = hard_no::audit_edit_plan(profile.as_ref(), &plan);
        crate::media::util::set(&mut plan, "hard_no_audit", audit);
        store::stamp_hash(&mut plan);
        store::save_plan(&self.app_data, &plan)?;
        let ep_id = plan
            .get("edit_plan_id")
            .and_then(Json::as_str)
            .unwrap_or("");
        let _ = self.store.append_session_unmapped(
            "studio",
            "hutch:studio",
            "edit plan created",
            Json::object(vec![
                ("edit_plan_id", Json::string(ep_id)),
                ("project_id", Json::string(&project_id)),
                ("state", Json::string("awaiting_confirmation")),
            ]),
        );
        Ok(plan)
    }
}

fn assemble_plan(
    project_id: &str,
    doc: &Json,
    body: &Json,
    profile: Option<&Json>,
    requested_style: Option<String>,
) -> Json {
    let style_id = profile
        .and_then(|p| p.get("profile_id"))
        .and_then(Json::as_str)
        .map(str::to_string)
        .or(requested_style);
    let safe_zone = profile
        .and_then(|p| p.get("safe_zone_default"))
        .and_then(Json::as_str)
        .unwrap_or("vertical_universal");
    let rev = doc.get("revision").and_then(Json::as_u64).unwrap_or(1);
    let edit_plan_id = format!("ep_{}_{rev}", crate::time::unix_millis());
    let cut_list = override_or(body, "cut_list", || derive_cut_list(doc));
    let zooms = override_or(body, "zooms_and_punch_ins", || {
        derive_punch_ins(doc, profile)
    });
    let words = override_or(body, "emphasized_caption_words", || {
        derive_emphasized_words(doc, body.get("words"))
    });
    let chapters = ensure_zero_chapter(override_or(body, "chapter_markers", || {
        derive_chapters(doc)
    }));
    let shorts = override_or(body, "proposed_shorts", || derive_shorts(doc, safe_zone));
    Json::object(vec![
        ("schema_version", Json::string(store::SCHEMA_VERSION)),
        ("edit_plan_id", Json::string(edit_plan_id)),
        ("project_id", Json::string(project_id)),
        (
            "style_profile_id",
            style_id.map(Json::string).unwrap_or(Json::Null),
        ),
        ("state", Json::string("awaiting_confirmation")),
        ("revision", Json::from(1u64)),
        ("last_approved_hash", Json::Null),
        ("selected_takes", array_or_empty(body, "selected_takes")),
        ("cut_list", cut_list),
        ("angle_switches", array_or_empty(body, "angle_switches")),
        ("zooms_and_punch_ins", zooms),
        ("b_roll_slots", array_or_empty(body, "b_roll_slots")),
        ("emphasized_caption_words", words),
        ("chapter_markers", chapters),
        ("proposed_shorts", shorts),
        ("approval", store::pending_approval()),
        ("created_at", Json::string(crate::time::now_rfc3339())),
    ])
}

fn override_or(body: &Json, key: &str, fallback: impl FnOnce() -> Json) -> Json {
    body.get(key)
        .filter(|v| v.as_array().is_some())
        .cloned()
        .unwrap_or_else(fallback)
}

fn array_or_empty(body: &Json, key: &str) -> Json {
    body.get(key)
        .filter(|v| v.as_array().is_some())
        .cloned()
        .unwrap_or_else(|| Json::Array(Vec::new()))
}

fn derive_cut_list(doc: &Json) -> Json {
    let mut out = Vec::new();
    let Some(tracks) = doc.get("tracks").and_then(Json::as_array) else {
        return Json::Array(out);
    };
    let Some(base) = tracks
        .iter()
        .find(|t| t.get("kind").and_then(Json::as_str) == Some("video"))
    else {
        return Json::Array(out);
    };
    for (idx, clip) in base
        .get("clips")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let clip_id = clip.get("id").and_then(Json::as_str).unwrap_or("clip");
        let asset = clip.get("asset").and_then(Json::as_str).unwrap_or("a1");
        let t_in = clip
            .get("timeline_in_us")
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let s_in = clip.get("source_in_us").and_then(Json::as_u64).unwrap_or(0);
        let s_out = clip
            .get("source_out_us")
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let t_out = t_in.saturating_add(s_out.saturating_sub(s_in));
        out.push(Json::object(vec![
            ("segment_id", Json::string(format!("seg_{:02}", idx + 1))),
            ("clip_id", Json::string(clip_id)),
            ("asset_id", Json::string(asset)),
            ("action", Json::string("keep")),
            ("source_in_us", Json::from(s_in)),
            ("source_out_us", Json::from(s_out)),
            ("timeline_in_us", Json::from(t_in)),
            ("timeline_out_us", Json::from(t_out)),
            ("reason", Json::string("base_cut")),
        ]));
    }
    Json::Array(out)
}

fn derive_punch_ins(doc: &Json, profile: Option<&Json>) -> Json {
    let dur = project::media_duration_us(doc);
    let cadence_s = profile
        .and_then(|p| p.get("pacing"))
        .and_then(|p| p.get("punch_in_cadence_s"))
        .and_then(Json::as_f64)
        .unwrap_or(12.0)
        .max(4.0);
    let scale = profile
        .and_then(|p| p.get("pacing"))
        .and_then(|p| p.get("punch_in_scale"))
        .and_then(Json::as_f64)
        .unwrap_or(1.12)
        .clamp(1.05, 1.30);
    let mut zooms = Vec::new();
    let step_us = (cadence_s * 1_000_000.0).round() as u64;
    let mut at = step_us / 2;
    let mut idx = 1usize;
    while at + 1_000_000 <= dur && idx <= 8 {
        zooms.push(Json::object(vec![
            ("zoom_id", Json::string(format!("zm_{idx:02}"))),
            ("segment_id", Json::string("seg_01")),
            ("at_us", Json::from(at)),
            ("duration_us", Json::from(1_500_000u64)),
            ("scale", Json::from(scale)),
            ("focus_x", Json::from(0.5)),
            ("focus_y", Json::from(0.45)),
        ]));
        at = at.saturating_add(step_us);
        idx += 1;
    }
    Json::Array(zooms)
}

fn derive_chapters(doc: &Json) -> Json {
    let Some(markers) = doc.get("markers").and_then(Json::as_array) else {
        return Json::Array(Vec::new());
    };
    Json::Array(markers.to_vec())
}

fn ensure_zero_chapter(mut chapters: Json) -> Json {
    let has_zero = chapters.as_array().is_some_and(|items| {
        items
            .iter()
            .any(|m| m.get("at_us").and_then(Json::as_u64) == Some(0))
    });
    if !has_zero && let Json::Array(ref mut items) = chapters {
        items.insert(
            0,
            Json::object(vec![
                ("at_us", Json::from(0u64)),
                ("label", Json::string("Intro")),
            ]),
        );
    }
    chapters
}

fn derive_shorts(doc: &Json, safe_zone: &str) -> Json {
    let dur = project::media_duration_us(doc);
    if dur == 0 {
        return Json::Array(Vec::new());
    }
    let clip_len = dur.min(30_000_000);
    Json::Array(vec![Json::object(vec![
        ("short_id", Json::string("short_01")),
        ("hook_text", Json::string("Key takeaway hook")),
        ("start_us", Json::from(0u64)),
        ("end_us", Json::from(clip_len)),
        ("aspect", Json::string("9:16")),
        ("safe_zone", Json::string(safe_zone)),
        (
            "target_platforms",
            Json::Array(vec![
                Json::string("youtube_short"),
                Json::string("instagram_reel"),
                Json::string("tiktok_video"),
            ]),
        ),
    ])])
}

fn derive_emphasized_words(doc: &Json, extra_words: Option<&Json>) -> Json {
    let mut picked = Vec::new();
    let push_word = |text: &str, out: &mut Vec<Json>| {
        if out.len() >= 12 {
            return;
        }
        let cleaned = text.trim_matches(|c: char| !c.is_alphanumeric());
        let is_num = cleaned.chars().any(|c| c.is_ascii_digit());
        if is_num || cleaned.len() >= 7 {
            out.push(Json::object(vec![
                ("text", Json::string(cleaned)),
                ("style", Json::string("accent_color")),
            ]));
        }
    };
    if let Some(items) = extra_words.and_then(Json::as_array) {
        for item in items {
            if let Some(t) = item.get("text").and_then(Json::as_str) {
                push_word(t, &mut picked);
            }
        }
    } else if let Some(tracks) = doc.get("tracks").and_then(Json::as_array) {
        for track in tracks {
            if track.get("kind").and_then(Json::as_str) != Some("subtitle") {
                continue;
            }
            for cue in track
                .get("cues")
                .and_then(Json::as_array)
                .into_iter()
                .flatten()
            {
                let text = cue.get("text").and_then(Json::as_str).unwrap_or("");
                for token in text.split_whitespace() {
                    push_word(token, &mut picked);
                }
            }
        }
    }
    Json::Array(picked)
}
