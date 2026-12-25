//! Project creation, listing, timeline operation and undo orchestration.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::json::Json;
use crate::media::util::{
    as_object, bad_request, optional_f64, optional_u64, reject_unknown, resolve_workspace_file,
    set, string_field,
};
use crate::media::{MediaService, RouteError, project, validate};

use super::project_build::{
    AssetInput, base_video_track, build_asset, map_clip_silences, parse_asset_inputs, parse_canvas,
    parse_name, resolve_asset_id, track_json, validate_silence_options,
};

type AssetEntry = (String, Json);
type AssetClip = (String, u64);
type ProbedAssets = (Vec<AssetEntry>, Vec<AssetClip>, Vec<AssetClip>);

impl MediaService {
    pub fn project_list(&self) -> Result<Json, RouteError> {
        project::list_projects(&self.app_data)
    }

    pub fn project_get(&self, project_id: &str) -> Result<Json, RouteError> {
        project::load_project(&self.app_data, project_id)
    }

    pub fn create_project(&self, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(
            body,
            &["name", "canvas", "assets"],
            "project create request",
        )?;
        let workspace = self.workspace_root()?;
        let name = parse_name(body)?;
        let canvas = parse_canvas(body.get("canvas"))?;
        let inputs = parse_asset_inputs(body)?;
        let (asset_entries, video_assets, audio_assets) = self.probe_assets(&workspace, inputs)?;
        let mut tracks = Vec::new();
        if !video_assets.is_empty() {
            tracks.push(track_json("v1", "video", &video_assets, "clip"));
        }
        if !audio_assets.is_empty() {
            tracks.push(track_json("a1", "audio", &audio_assets, "audio"));
        }
        let mut entries = vec![
            ("schema_version", Json::string(validate::SCHEMA_VERSION)),
            ("project_id", Json::string(project::generate_project_id())),
            ("revision", Json::from(1)),
            ("canvas", canvas),
            ("assets", Json::Object(asset_entries)),
            ("tracks", Json::Array(tracks)),
        ];
        if let Some(name) = name {
            entries.push(("name", Json::string(name)));
        }
        let doc = Json::Object(
            entries
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
        );
        validate::validate_project(&doc, "project")?;
        project::create_project(&self.app_data, &doc)
    }

    pub fn project_op(&self, project_id: &str, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(body, &["expected_revision", "op"], "timeline op request")?;
        let expected = optional_u64(body, "expected_revision", "timeline op request")?;
        let op_value = body
            .get("op")
            .ok_or_else(|| bad_request("invalid_operation", "op is required"))?;
        as_object(op_value, "op")?;
        let mut op = op_value.clone();
        let _guard = crate::media::lock(&self.project_lock);
        let workspace = self.workspace_root()?;
        let profile = crate::media::style::load_effective_profile(&self.app_data, &workspace, None);
        if profile.as_ref().is_some_and(|p| {
            p.get("confirmed_at")
                .is_some_and(|v| !matches!(v, Json::Null))
        }) {
            crate::media::style::hard_no::audit_timeline_op(profile.as_ref(), &op)?;
        }
        if op.get("type").and_then(Json::as_str) == Some("remove_silence")
            && op.get("silences").is_none()
        {
            let silences = self.detect_timeline_silences(project_id, &op)?;
            set(&mut op, "silences", silences);
        }
        project::apply_project_op(&self.app_data, project_id, &op, expected)
    }

    pub fn project_undo(&self, project_id: &str, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(body, &["expected_revision"], "undo request")?;
        let expected = optional_u64(body, "expected_revision", "undo request")?;
        let _guard = crate::media::lock(&self.project_lock);
        project::undo_project(&self.app_data, project_id, expected)
    }

    fn probe_assets(
        &self,
        workspace: &Path,
        inputs: Vec<AssetInput>,
    ) -> Result<ProbedAssets, RouteError> {
        let mut entries = Vec::new();
        let mut video_assets = Vec::new();
        let mut audio_assets = Vec::new();
        let mut used_ids = BTreeSet::new();
        for (index, input) in inputs.into_iter().enumerate() {
            let id = resolve_asset_id(input.id, index, &mut used_ids)?;
            let resolved = resolve_workspace_file(workspace, &input.path, "asset source")?;
            let probe = self.host_call(
                "probe",
                vec![(
                    "path".to_string(),
                    Json::string(resolved.to_string_lossy().to_string()),
                )],
                30_000,
            )?;
            let (asset, kind, duration) =
                build_asset(workspace, &resolved, &probe, input.kind.as_deref())?;
            entries.push((id.clone(), asset));
            if kind == "video" {
                video_assets.push((id, duration));
            } else {
                audio_assets.push((id, duration));
            }
        }
        Ok((entries, video_assets, audio_assets))
    }

    fn detect_timeline_silences(&self, project_id: &str, op: &Json) -> Result<Json, RouteError> {
        let doc = project::load_project(&self.app_data, project_id)?;
        let workspace = self.workspace_root()?;
        let threshold_db = optional_f64(op, "threshold_db", "op")?;
        let min_silence_ms = optional_u64(op, "min_silence_ms", "op")?;
        validate_silence_options(threshold_db, min_silence_ms)?;
        let base = base_video_track(&doc)?;
        let clips = base
            .get("clips")
            .and_then(Json::as_array)
            .filter(|clips| !clips.is_empty())
            .ok_or_else(|| bad_request("empty_timeline", "base video track has no clips"))?;
        let mut cache: std::collections::HashMap<PathBuf, Json> = std::collections::HashMap::new();
        let mut mapped = Vec::new();
        for clip in clips {
            let asset_id = string_field(clip, "asset", "clip")?;
            let asset = super::resolve_asset_path(&workspace, &doc, &asset_id)?;
            let analysis =
                self.analyze_for_silence(&asset, threshold_db, min_silence_ms, &mut cache)?;
            map_clip_silences(clip, &analysis, &mut mapped)?;
        }
        Ok(Json::Array(mapped))
    }

    fn analyze_for_silence(
        &self,
        asset: &Path,
        threshold_db: Option<f64>,
        min_silence_ms: Option<u64>,
        cache: &mut std::collections::HashMap<PathBuf, Json>,
    ) -> Result<Json, RouteError> {
        if let Some(cached) = cache.get(asset) {
            return Ok(cached.clone());
        }
        let mut fields = vec![
            (
                "path".to_string(),
                Json::string(asset.to_string_lossy().to_string()),
            ),
            ("scenes".to_string(), Json::from(false)),
        ];
        if let Some(value) = threshold_db {
            fields.push(("silence_db".to_string(), Json::from(value)));
        }
        if let Some(value) = min_silence_ms {
            fields.push(("min_silence_ms".to_string(), Json::from(value)));
        }
        let result = self.host_call("analyze", fields, self.config()?.timeout_ms.max(120_000))?;
        cache.insert(asset.to_path_buf(), result.clone());
        Ok(result)
    }
}
