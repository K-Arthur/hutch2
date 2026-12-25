//! Versioned `CreatorStyleProfile` store under `<app-data>/studio/style-profiles/`
//! with optional workspace `.hutch/creator-style.json` override merging that
//! never discards user `hard_no` blocks.

pub mod analyze;
pub mod hard_no;

use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::media::util::{bad_request, error, set};
use crate::media::{MediaService, RouteError, validate};
use crate::sha256::sha256_hex;
use crate::supervisor::paths::write_atomic;

pub const SCHEMA_VERSION: &str = crate::versions::STUDIO_PLAN_SCHEMA_VERSION;

pub fn profiles_dir(app_data: &Path) -> PathBuf {
    app_data.join("studio").join("style-profiles")
}

pub fn profile_path(app_data: &Path, profile_id: &str) -> PathBuf {
    profiles_dir(app_data).join(format!("{profile_id}.json"))
}

pub fn compute_profile_hash(profile: &Json) -> String {
    let mut clone = profile.clone();
    crate::media::util::remove(&mut clone, "confirmed_at");
    crate::media::util::remove(&mut clone, "confirmed_hash");
    crate::media::util::remove(&mut clone, "updated_at");
    format!("sha256:{}", sha256_hex(clone.to_string().as_bytes()))
}

pub fn save_style_profile(app_data: &Path, input: &Json) -> Result<Json, RouteError> {
    let profile_id = input
        .get("profile_id")
        .and_then(Json::as_str)
        .unwrap_or("style_default");
    if !validate::valid_id(profile_id) {
        return Err(bad_request("invalid_profile_id", "profile_id is malformed"));
    }
    let existing = load_style_profile_raw(app_data, profile_id).ok();
    let next_version = existing
        .as_ref()
        .and_then(|p| p.get("version"))
        .and_then(Json::as_u64)
        .map(|v| v + 1)
        .unwrap_or(1);
    let mut profile = input.clone();
    set(&mut profile, "schema_version", Json::string(SCHEMA_VERSION));
    set(&mut profile, "profile_id", Json::string(profile_id));
    set(&mut profile, "version", Json::from(next_version));
    set(
        &mut profile,
        "updated_at",
        Json::string(crate::time::now_rfc3339()),
    );
    if profile.get("hard_no").is_none() {
        set(&mut profile, "hard_no", Json::Array(Vec::new()));
    }
    if profile.get("confirmed_at").is_none() {
        set(&mut profile, "confirmed_at", Json::Null);
    }
    if profile.get("confirmed_hash").is_none() {
        set(&mut profile, "confirmed_hash", Json::Null);
    }
    let path = profile_path(app_data, profile_id);
    write_atomic(&path, &format!("{profile}\n")).map_err(|err| {
        error(
            500,
            "style_write_failed",
            format!("cannot write profile: {err}"),
        )
    })?;
    Ok(profile)
}

pub fn load_style_profile_raw(app_data: &Path, profile_id: &str) -> Result<Json, RouteError> {
    if !validate::valid_id(profile_id) {
        return Err(bad_request("invalid_profile_id", "profile_id is malformed"));
    }
    let path = profile_path(app_data, profile_id);
    let text = std::fs::read_to_string(&path).map_err(|_| {
        error(
            404,
            "style_profile_not_found",
            format!("style profile {profile_id} does not exist"),
        )
    })?;
    json::parse(&text).map_err(|err| error(500, "style_corrupt", format!("{profile_id}: {err}")))
}

pub fn load_effective_profile(
    app_data: &Path,
    workspace: &Path,
    profile_id: Option<&str>,
) -> Option<Json> {
    let base = match profile_id {
        Some(id) => load_style_profile_raw(app_data, id).ok(),
        None => load_active_profile(app_data),
    };
    let ws_path = workspace.join(".hutch").join("creator-style.json");
    let ws_override = std::fs::read_to_string(&ws_path)
        .ok()
        .and_then(|t| json::parse(&t).ok());
    match (base, ws_override) {
        (Some(user), Some(ws)) => Some(merge_preserving_user_hard_no(&user, &ws)),
        (Some(user), None) => Some(user),
        (None, Some(ws)) => Some(ws),
        (None, None) => None,
    }
}

fn load_active_profile(app_data: &Path) -> Option<Json> {
    if let Ok(def) = load_style_profile_raw(app_data, "style_default") {
        return Some(def);
    }
    let list = list_style_profiles(app_data).ok()?;
    let confirmed = list.iter().find(|p| {
        p.get("confirmed_at")
            .is_some_and(|v| !matches!(v, Json::Null))
    });
    confirmed.cloned().or_else(|| list.into_iter().next())
}

fn merge_preserving_user_hard_no(user: &Json, ws: &Json) -> Json {
    let mut merged = user.clone();
    if let Some(entries) = ws.as_object() {
        for (key, value) in entries {
            if key == "hard_no" || key == "confirmed_at" || key == "confirmed_hash" {
                continue;
            }
            set(&mut merged, key, value.clone());
        }
    }
    let mut rules: Vec<Json> = user
        .get("hard_no")
        .and_then(Json::as_array)
        .map(ToOwned::to_owned)
        .unwrap_or_default();
    if let Some(ws_rules) = ws.get("hard_no").and_then(Json::as_array) {
        for ws_rule in ws_rules {
            let name = ws_rule.get("rule").and_then(Json::as_str).unwrap_or("");
            let already = rules
                .iter()
                .any(|r| r.get("rule").and_then(Json::as_str) == Some(name));
            if !already {
                rules.push(ws_rule.clone());
            }
        }
    }
    set(&mut merged, "hard_no", Json::Array(rules));
    merged
}

pub fn list_style_profiles(app_data: &Path) -> Result<Vec<Json>, RouteError> {
    let root = profiles_dir(app_data);
    let entries = match std::fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => {
            return Err(error(
                500,
                "style_unreadable",
                format!("cannot read style profiles: {err}"),
            ));
        }
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(id) = name.strip_suffix(".json") else {
            continue;
        };
        if let Ok(profile) = load_style_profile_raw(app_data, id) {
            out.push(profile);
        }
    }
    out.sort_by(|a, b| {
        a.get("profile_id")
            .and_then(Json::as_str)
            .cmp(&b.get("profile_id").and_then(Json::as_str))
    });
    Ok(out)
}

pub fn delete_style_profile(app_data: &Path, profile_id: &str) -> Result<Json, RouteError> {
    if !validate::valid_id(profile_id) {
        return Err(bad_request("invalid_profile_id", "profile_id is malformed"));
    }
    let path = profile_path(app_data, profile_id);
    if !path.exists() {
        return Err(error(
            404,
            "style_profile_not_found",
            format!("style profile {profile_id} does not exist"),
        ));
    }
    std::fs::remove_file(&path)
        .map_err(|err| error(500, "style_delete_failed", format!("delete failed: {err}")))?;
    Ok(Json::object(vec![
        ("deleted", Json::from(true)),
        ("profile_id", Json::string(profile_id)),
    ]))
}

impl MediaService {
    pub fn style_profile_list(&self) -> Result<Json, RouteError> {
        list_style_profiles(&self.app_data).map(Json::Array)
    }

    pub fn style_profile_get(&self, profile_id: &str) -> Result<Json, RouteError> {
        let workspace = self.workspace_root()?;
        load_effective_profile(&self.app_data, &workspace, Some(profile_id)).ok_or_else(|| {
            error(
                404,
                "style_profile_not_found",
                format!("style profile {profile_id} does not exist"),
            )
        })
    }

    pub fn style_profile_save(&self, body: &Json) -> Result<Json, RouteError> {
        save_style_profile(&self.app_data, body)
    }

    pub fn style_profile_delete(&self, profile_id: &str) -> Result<Json, RouteError> {
        delete_style_profile(&self.app_data, profile_id)
    }

    pub fn style_profile_confirm(&self, profile_id: &str) -> Result<Json, RouteError> {
        let mut profile = load_style_profile_raw(&self.app_data, profile_id)?;
        let hash = compute_profile_hash(&profile);
        let now = crate::time::now_rfc3339();
        set(&mut profile, "confirmed_at", Json::string(&now));
        set(&mut profile, "confirmed_hash", Json::string(&hash));
        let path = profile_path(&self.app_data, profile_id);
        write_atomic(&path, &format!("{profile}\n"))
            .map_err(|err| error(500, "style_write_failed", format!("write failed: {err}")))?;
        let _ = self.store.append_session_unmapped(
            "studio",
            "hutch:studio",
            "style profile confirmed",
            Json::object(vec![
                ("profile_id", Json::string(profile_id)),
                ("confirmed_hash", Json::string(&hash)),
                ("confirmed_at", Json::string(&now)),
            ]),
        );
        Ok(profile)
    }
}
