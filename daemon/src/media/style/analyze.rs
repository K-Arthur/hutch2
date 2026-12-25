//! `style_analyze` workflow: inspects workspace sample edited videos via
//! `hutch-media style_measure` and proposes a draft `CreatorStyleProfile` for
//! explicit user confirmation.

use std::path::Path;

use crate::json::Json;
use crate::media::util::{
    bad_request, optional_string, reject_unknown, resolve_workspace_file, set,
};
use crate::media::{MediaService, RouteError};

use super::{SCHEMA_VERSION, save_style_profile};

impl MediaService {
    pub fn style_analyze(&self, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(
            body,
            &["paths", "profile_id", "name", "hard_no", "save"],
            "style_analyze",
        )?;
        let paths = body
            .get("paths")
            .and_then(Json::as_array)
            .filter(|items| !items.is_empty() && items.len() <= 10)
            .ok_or_else(|| {
                bad_request(
                    "invalid_request",
                    "paths must contain 1..=10 reference video paths",
                )
            })?;
        let workspace = self.workspace_root()?;
        let (refs, agg) = self.measure_all_refs(&workspace, paths)?;
        let profile_id = optional_string(body, "profile_id", "style_analyze")?
            .unwrap_or_else(|| "style_proposed".to_string());
        let name = optional_string(body, "name", "style_analyze")?
            .unwrap_or_else(|| "Proposed Creator Style".to_string());
        let hard_no = body
            .get("hard_no")
            .cloned()
            .filter(|v| v.as_array().is_some())
            .unwrap_or_else(default_hard_no);
        let mut profile = build_proposed_profile(&profile_id, &name, refs, &agg, hard_no);
        let save = body.get("save").and_then(Json::as_bool).unwrap_or(false);
        if save {
            profile = save_style_profile(&self.app_data, &profile)?;
        }
        Ok(Json::object(vec![
            ("proposed", Json::from(true)),
            ("confirmed", Json::from(false)),
            ("saved", Json::from(save)),
            ("profile", profile),
        ]))
    }

    fn measure_all_refs(
        &self,
        workspace: &Path,
        paths: &[Json],
    ) -> Result<(Vec<Json>, StyleAgg), RouteError> {
        let mut refs = Vec::new();
        let mut agg = StyleAgg::default();
        for entry in paths {
            let rel = entry
                .as_str()
                .ok_or_else(|| bad_request("invalid_request", "paths entries must be strings"))?;
            let resolved = resolve_workspace_file(workspace, rel, "reference video")?;
            let measured = self.measure_reference_video(&resolved)?;
            agg.push(&measured);
            refs.push(Json::object(vec![
                ("path", Json::string(rel)),
                ("observed", measured),
            ]));
        }
        Ok((refs, agg))
    }

    fn measure_reference_video(&self, resolved: &Path) -> Result<Json, RouteError> {
        self.host_call(
            "style_measure",
            vec![(
                "path".to_string(),
                Json::string(resolved.to_string_lossy().to_string()),
            )],
            60_000,
        )
    }
}

#[derive(Default)]
struct StyleAgg {
    shots: Vec<f64>,
    lufs: Vec<f64>,
    tps: Vec<f64>,
    pauses: Vec<f64>,
    portrait: usize,
    landscape: usize,
}

impl StyleAgg {
    fn push(&mut self, measured: &Json) {
        if let Some(shot) = measured.get("median_shot_length_s").and_then(Json::as_f64) {
            self.shots.push(shot);
        }
        if let Some(lufs) = measured.get("integrated_lufs").and_then(Json::as_f64) {
            self.lufs.push(lufs);
        }
        if let Some(tp) = measured.get("true_peak_dbtp").and_then(Json::as_f64) {
            self.tps.push(tp);
        }
        if let Some(pause) = measured.get("median_pause_ms").and_then(Json::as_u64)
            && pause > 0
        {
            self.pauses.push(pause as f64);
        }
        let w = measured.get("width").and_then(Json::as_u64).unwrap_or(0);
        let h = measured.get("height").and_then(Json::as_u64).unwrap_or(0);
        if h > w {
            self.portrait += 1;
        } else if w > 0 {
            self.landscape += 1;
        }
    }
}

fn build_proposed_profile(
    profile_id: &str,
    name: &str,
    refs: Vec<Json>,
    agg: &StyleAgg,
    hard_no: Json,
) -> Json {
    let avg_shot = median_f64(&agg.shots).unwrap_or(3.5);
    let pause_ms = median_f64(&agg.pauses).unwrap_or(350.0).round() as u64;
    let lufs = median_f64(&agg.lufs).unwrap_or(-14.0).clamp(-30.0, -6.0);
    let tp = median_f64(&agg.tps).unwrap_or(-1.0).min(-1.0);
    let safe_zone = if agg.portrait >= agg.landscape && agg.portrait > 0 {
        "vertical_universal"
    } else {
        "youtube_long"
    };
    let mut profile = Json::object(vec![
        ("schema_version", Json::string(SCHEMA_VERSION)),
        ("version", Json::from(1u64)),
        ("profile_id", Json::string(profile_id)),
        ("scope", Json::string("user")),
        ("name", Json::string(name)),
        ("confirmed_at", Json::Null),
        ("confirmed_hash", Json::Null),
        ("reference_videos", Json::Array(refs)),
        ("pacing", default_pacing(avg_shot, pause_ms)),
        ("captions", default_captions()),
        ("safe_zone_default", Json::string(safe_zone)),
        ("audio_and_music", default_audio(lufs, tp)),
        ("folder_layout", default_folders()),
        ("hard_no", hard_no),
    ]);
    set(
        &mut profile,
        "updated_at",
        Json::string(crate::time::now_rfc3339()),
    );
    profile
}

fn default_pacing(avg_shot: f64, pause_ms: u64) -> Json {
    Json::object(vec![
        ("min_silence_ms", Json::from(pause_ms.clamp(200, 1200))),
        ("keep_pad_ms", Json::from(80u64)),
        ("avg_shot_length_long_s", Json::from(avg_shot.max(2.0))),
        (
            "avg_shot_length_short_s",
            Json::from((avg_shot * 0.65).clamp(1.2, 5.0)),
        ),
        ("punch_in_cadence_s", Json::from(10.0)),
        ("punch_in_scale", Json::from(1.12)),
        ("cut_style", Json::string("j_l_cut")),
    ])
}

fn default_captions() -> Json {
    Json::object(vec![
        ("preset", Json::string("word_highlight")),
        ("font", Json::string("Inter")),
        ("size", Json::from(58u64)),
        ("primary_color", Json::string("#FFFFFF")),
        ("active_color", Json::string("#FFD166")),
        ("outline_px", Json::from(4u64)),
        ("max_words_per_line", Json::from(4u64)),
        ("casing", Json::string("sentence")),
    ])
}

fn default_audio(lufs: f64, tp: f64) -> Json {
    Json::object(vec![
        ("target_lufs", Json::from(lufs)),
        ("true_peak_dbtp", Json::from(tp)),
        ("music_duck_db", Json::from(-24.0)),
        ("sfx_intensity", Json::string("subtle")),
    ])
}

fn default_folders() -> Json {
    Json::object(vec![
        ("raw_footage", Json::string("footage/raw")),
        ("b_roll", Json::string("footage/b-roll")),
        ("music", Json::string("audio/music")),
        ("renders", Json::string("renders")),
        ("exports", Json::string("exports")),
        ("nle_exports", Json::string("exports/nle")),
    ])
}

fn default_hard_no() -> Json {
    Json::Array(vec![
        Json::object(vec![
            ("id", Json::string("hn_caps")),
            ("rule", Json::string("no_all_caps_captions")),
            ("scope", Json::string("captions")),
            ("severity", Json::string("block")),
        ]),
        Json::object(vec![
            ("id", Json::string("hn_whoosh")),
            ("rule", Json::string("no_stock_whoosh_sfx")),
            ("scope", Json::string("audio")),
            ("severity", Json::string("block")),
        ]),
    ])
}

fn median_f64(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        Some((sorted[mid - 1] + sorted[mid]) / 2.0)
    } else {
        Some(sorted[mid])
    }
}
