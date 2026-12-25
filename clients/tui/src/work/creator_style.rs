//! The creator style profile and its hard-no rules, as the TUI reads and edits
//! them. An edit changes only the `hard_no` list: every other key in the saved
//! profile, including ones this client does not know about, is kept.

use serde_json::{Value, json};

use super::creator_text::{str_at, str_field, u64_field};
use crate::versions::STYLE_PROFILE_SCHEMA_VERSION;

/// `(rule, scope, label)`. Same list as Settings > Video editor on the Desktop.
pub const HARD_NO_CATALOG: [(&str, &str, &str); 7] = [
    ("no_all_caps_captions", "captions", "No all-caps captions"),
    (
        "no_stock_whoosh_sfx",
        "audio",
        "No stock whoosh sound effects",
    ),
    ("no_fast_zoom_cuts", "zoom", "No fast zoom cuts"),
    (
        "no_broll_over_talking_head_hook",
        "b-roll",
        "No B-roll over a talking-head hook",
    ),
    ("no_ai_generated_faces", "b-roll", "No AI-generated faces"),
    (
        "no_vertical_crop_without_safe_zone",
        "reframe",
        "No vertical crop without a safe zone",
    ),
    (
        "no_publish_without_nle_polish",
        "publish",
        "No publishing before an NLE polish export",
    ),
];

#[derive(Clone, Debug, PartialEq)]
pub struct RuleRow {
    pub id: String,
    pub rule: String,
    pub label: String,
    pub severity: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StyleCard {
    pub profile_id: String,
    pub name: String,
    pub version: u64,
    pub confirmed: bool,
    pub references: usize,
    pub rules: Vec<RuleRow>,
}

pub fn rule_label(rule: &str) -> String {
    HARD_NO_CATALOG
        .iter()
        .find(|(known, _, _)| *known == rule)
        .map_or_else(
            || rule.replace('_', " "),
            |(_, _, label)| (*label).to_string(),
        )
}

impl StyleCard {
    pub fn from_json(profile: &Value) -> Self {
        let rules = profile
            .get("hard_no")
            .and_then(Value::as_array)
            .map_or_else(Vec::new, |all| {
                all.iter()
                    .map(|r| RuleRow {
                        id: str_field(r, "id"),
                        rule: str_field(r, "rule"),
                        label: rule_label(str_at(r, "rule")),
                        severity: str_field(r, "severity"),
                    })
                    .collect()
            });
        Self {
            profile_id: str_field(profile, "profile_id"),
            name: str_field(profile, "name"),
            version: u64_field(profile, "version"),
            confirmed: profile.get("confirmed_at").is_some_and(|c| !c.is_null()),
            references: profile
                .get("reference_videos")
                .and_then(Value::as_array)
                .map_or(0, Vec::len),
            rules,
        }
    }
}

/// What Studio uses before anyone has saved a style. Matches the Desktop's
/// first style and the engine's own defaults.
pub fn default_profile() -> Value {
    json!({
        "schema_version": STYLE_PROFILE_SCHEMA_VERSION,
        "profile_id": "style_default",
        "scope": "user",
        "name": "My style",
        "reference_videos": [],
        "pacing": { "min_silence_ms": 350, "keep_pad_ms": 80, "punch_in_cadence_s": 12, "punch_in_scale": 1.12, "cut_style": "j_l_cut" },
        "captions": { "preset": "word_highlight", "font": "Inter", "size": 58, "max_words_per_line": 4, "casing": "sentence" },
        "safe_zone_default": "youtube_long",
        "audio_and_music": { "target_lufs": -14, "true_peak_dbtp": -1, "music_duck_db": -24, "sfx_intensity": "subtle" },
        "folder_layout": {},
        "hard_no": []
    })
}

fn severity_ok(severity: &str) -> Result<(), String> {
    if matches!(severity, "block" | "warn") {
        Ok(())
    } else {
        Err(format!("severity must be block or warn, not {severity}"))
    }
}

fn rules_mut(profile: &mut Value) -> Result<&mut Vec<Value>, String> {
    let object = profile
        .as_object_mut()
        .ok_or("the saved style is not a JSON object")?;
    object
        .entry("hard_no")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or_else(|| "the saved style has a hard_no that is not a list".to_string())
}

/// Editing un-confirms the style; the caller confirms it again once saved.
fn unconfirm(profile: &mut Value) {
    if let Some(object) = profile.as_object_mut() {
        object.insert("confirmed_at".into(), Value::Null);
        object.insert("confirmed_hash".into(), Value::Null);
    }
}

pub fn with_hard_no(profile: &mut Value, rule: &str, severity: &str) -> Result<(), String> {
    severity_ok(severity)?;
    let (_, scope, _) = HARD_NO_CATALOG
        .iter()
        .find(|(known, _, _)| *known == rule)
        .ok_or_else(|| format!("{rule} is not a hard-no rule Studio knows"))?;
    let rules = rules_mut(profile)?;
    if rules.iter().any(|r| str_at(r, "rule") == rule) {
        return Err(format!("{rule} is already on the list"));
    }
    let id: String = format!("hn_{}", rule.trim_start_matches("no_"))
        .chars()
        .take(40)
        .collect();
    rules.push(json!({ "id": id, "rule": rule, "scope": scope, "severity": severity }));
    unconfirm(profile);
    Ok(())
}

pub fn remove_hard_no(profile: &mut Value, rule: &str) -> Result<(), String> {
    let rules = rules_mut(profile)?;
    let before = rules.len();
    rules.retain(|r| str_at(r, "rule") != rule);
    if rules.len() == before {
        return Err(format!("{rule} is not on the list"));
    }
    unconfirm(profile);
    Ok(())
}

pub fn set_severity(profile: &mut Value, rule: &str, severity: &str) -> Result<(), String> {
    severity_ok(severity)?;
    let rules = rules_mut(profile)?;
    let found = rules
        .iter_mut()
        .find(|r| str_at(r, "rule") == rule)
        .ok_or_else(|| format!("{rule} is not on the list"))?;
    found["severity"] = json!(severity);
    unconfirm(profile);
    Ok(())
}
