//! Deterministic `hard_no` constraint evaluator for `CreatorStyleProfile`.
//! Evaluated in Rust before applying timeline ops, approving EditPlans, or
//! clearing delivery — never left as soft prompt guidance.

use crate::json::Json;

pub fn audit_edit_plan(profile: Option<&Json>, plan: &Json) -> Json {
    let Some(rules) = profile
        .and_then(|p| p.get("hard_no"))
        .and_then(Json::as_array)
    else {
        return pass_receipt();
    };
    let mut violations = Vec::new();
    let mut warnings = Vec::new();
    for rule_entry in rules {
        let Some((id, rule, severity)) = parse_rule(rule_entry) else {
            continue;
        };
        let detail = check_plan_rule(rule, plan);
        record_result(&id, rule, severity, detail, &mut violations, &mut warnings);
    }
    build_receipt(violations, warnings)
}

pub fn audit_timeline_op(profile: Option<&Json>, op: &Json) -> Result<(), (u16, String, String)> {
    let Some(rules) = profile
        .and_then(|p| p.get("hard_no"))
        .and_then(Json::as_array)
    else {
        return Ok(());
    };
    let op_type = op.get("type").and_then(Json::as_str).unwrap_or("");
    for rule_entry in rules {
        let Some((_, rule, severity)) = parse_rule(rule_entry) else {
            continue;
        };
        if severity != "block" {
            continue;
        }
        let detail = match (rule, op_type) {
            ("no_all_caps_captions", "set_captions") => check_caps_in_op(op),
            ("no_stock_whoosh_sfx", "insert_clip") => check_whoosh_in_op(op),
            ("no_fast_zoom_cuts", "set_reframe") => check_fast_zoom_in_op(op),
            _ => None,
        };
        if let Some(msg) = detail {
            return Err((
                409,
                "hard_no_violation".to_string(),
                format!("blocked by hard_no rule '{rule}': {msg}"),
            ));
        }
    }
    Ok(())
}

fn parse_rule(entry: &Json) -> Option<(String, &str, &str)> {
    let rule = entry.get("rule").and_then(Json::as_str)?;
    let id = entry
        .get("id")
        .and_then(Json::as_str)
        .unwrap_or(rule)
        .to_string();
    let severity = entry
        .get("severity")
        .and_then(Json::as_str)
        .unwrap_or("block");
    Some((id, rule, severity))
}

fn check_plan_rule(rule: &str, plan: &Json) -> Option<String> {
    match rule {
        "no_all_caps_captions" => check_caps_in_plan(plan),
        "no_stock_whoosh_sfx" => check_whoosh_in_plan(plan),
        "no_broll_over_talking_head_hook" => check_hook_broll_in_plan(plan),
        "no_fast_zoom_cuts" => check_fast_zoom_in_plan(plan),
        "no_ai_generated_faces" => check_ai_faces_in_plan(plan),
        "no_vertical_crop_without_safe_zone" => check_vertical_safe_zone(plan),
        "no_publish_without_nle_polish" => {
            let exported = plan
                .get("nle_exported")
                .and_then(Json::as_bool)
                .unwrap_or(false);
            (!exported).then(|| "plan requires NLE polish export before publish".to_string())
        }
        _ => None,
    }
}

fn check_caps_in_plan(plan: &Json) -> Option<String> {
    if let Some(words) = plan
        .get("emphasized_caption_words")
        .and_then(Json::as_array)
    {
        for word in words {
            let text = word
                .as_str()
                .or_else(|| word.get("text").and_then(Json::as_str))
                .unwrap_or("");
            if has_all_caps_run(text) {
                return Some(format!("all-caps caption text detected: {text:?}"));
            }
        }
    }
    None
}

fn check_caps_in_op(op: &Json) -> Option<String> {
    if let Some(cues) = op.get("cues").and_then(Json::as_array) {
        for cue in cues {
            let text = cue.get("text").and_then(Json::as_str).unwrap_or("");
            if has_all_caps_run(text) {
                return Some(format!("all-caps caption cue detected: {text:?}"));
            }
        }
    }
    if let Some(words) = op.get("words").and_then(Json::as_array) {
        for word in words {
            let text = word.get("text").and_then(Json::as_str).unwrap_or("");
            if has_all_caps_run(text) {
                return Some(format!("all-caps caption word detected: {text:?}"));
            }
        }
    }
    None
}

pub fn has_all_caps_run(text: &str) -> bool {
    for token in text.split(|ch: char| !ch.is_alphabetic()) {
        if token.len() >= 4 && token.chars().all(|ch| ch.is_ascii_uppercase()) {
            return true;
        }
    }
    false
}

fn check_whoosh_in_plan(plan: &Json) -> Option<String> {
    for key in ["sfx", "b_roll_slots", "music_and_sfx"] {
        if let Some(items) = plan.get(key).and_then(Json::as_array) {
            for item in items {
                let raw = item.to_string().to_ascii_lowercase();
                if raw.contains("whoosh") {
                    return Some(format!("stock whoosh SFX referenced in {key}"));
                }
            }
        }
    }
    None
}

fn check_whoosh_in_op(op: &Json) -> Option<String> {
    op.to_string()
        .to_ascii_lowercase()
        .contains("whoosh")
        .then(|| "stock whoosh asset referenced in insert_clip".to_string())
}

fn check_hook_broll_in_plan(plan: &Json) -> Option<String> {
    let slots = plan.get("b_roll_slots").and_then(Json::as_array)?;
    for slot in slots {
        let start = slot
            .get("timeline_in_us")
            .and_then(Json::as_u64)
            .unwrap_or(u64::MAX);
        if start < 5_000_000 {
            return Some(format!("B-roll overlaps talking-head hook at {start} us"));
        }
    }
    None
}

fn check_fast_zoom_in_plan(plan: &Json) -> Option<String> {
    let zooms = plan.get("zooms_and_punch_ins").and_then(Json::as_array)?;
    let mut prev_at: Option<u64> = None;
    for zoom in zooms {
        let at = zoom.get("at_us").and_then(Json::as_u64).unwrap_or(0);
        let dur = zoom
            .get("duration_us")
            .and_then(Json::as_u64)
            .unwrap_or(1_500_000);
        let scale = zoom.get("scale").and_then(Json::as_f64).unwrap_or(1.1);
        if dur < 500_000 || scale > 1.35 {
            return Some(format!("fast/aggressive zoom at {at} us ({scale:.2}x)"));
        }
        if let Some(prev) = prev_at
            && at.saturating_sub(prev) < 3_000_000
        {
            return Some(format!("consecutive zooms too close at {at} us"));
        }
        prev_at = Some(at);
    }
    None
}

fn check_fast_zoom_in_op(op: &Json) -> Option<String> {
    let scale = op.get("zoom").and_then(Json::as_f64).unwrap_or(1.0);
    if scale > 1.35 {
        return Some(format!("reframe zoom {scale:.2}x exceeds 1.35x limit"));
    }
    if let Some(frames) = op.get("keyframes").and_then(Json::as_array) {
        let mut prev_at: Option<u64> = None;
        for kf in frames {
            let at = kf.get("at_us").and_then(Json::as_u64).unwrap_or(0);
            let z = kf.get("zoom").and_then(Json::as_f64).unwrap_or(1.0);
            if z > 1.35 {
                return Some(format!("keyframe zoom {z:.2}x exceeds 1.35x limit"));
            }
            if let Some(prev) = prev_at
                && at.saturating_sub(prev) < 500_000
            {
                return Some(format!("rapid zoom transition at {at} us"));
            }
            prev_at = Some(at);
        }
    }
    None
}

fn check_ai_faces_in_plan(plan: &Json) -> Option<String> {
    let slots = plan.get("b_roll_slots").and_then(Json::as_array)?;
    for slot in slots {
        let source = slot.get("source").and_then(Json::as_str).unwrap_or("");
        let has_face = slot
            .get("contains_ai_face")
            .and_then(Json::as_bool)
            .unwrap_or(false)
            || slot
                .get("tags")
                .and_then(Json::as_array)
                .is_some_and(|tags| {
                    tags.iter().any(|t| {
                        t.as_str()
                            .is_some_and(|s| matches!(s, "face" | "portrait" | "human_face"))
                    })
                });
        if source.contains("videogen") && has_face {
            return Some("AI-generated human face requested in b_roll_slots".to_string());
        }
    }
    None
}

fn check_vertical_safe_zone(plan: &Json) -> Option<String> {
    let shorts = plan.get("proposed_shorts").and_then(Json::as_array)?;
    for short in shorts {
        let sz = short
            .get("safe_zone")
            .and_then(Json::as_str)
            .unwrap_or("none");
        if sz.is_empty() || sz == "none" {
            return Some("vertical short missing safe_zone preset".to_string());
        }
    }
    None
}

fn record_result(
    id: &str,
    rule: &str,
    severity: &str,
    detail: Option<String>,
    violations: &mut Vec<Json>,
    warnings: &mut Vec<Json>,
) {
    let Some(message) = detail else {
        return;
    };
    let item = Json::object(vec![
        ("id", Json::string(id)),
        ("rule", Json::string(rule)),
        ("severity", Json::string(severity)),
        ("message", Json::string(message)),
    ]);
    if severity == "block" {
        violations.push(item);
    } else {
        warnings.push(item);
    }
}

fn pass_receipt() -> Json {
    build_receipt(Vec::new(), Vec::new())
}

fn build_receipt(violations: Vec<Json>, warnings: Vec<Json>) -> Json {
    let passed = violations.is_empty();
    Json::object(vec![
        ("passed", Json::from(passed)),
        ("violations", Json::Array(violations)),
        ("warnings", Json::Array(warnings)),
    ])
}
