use std::io::Write;
use std::path::{Path, PathBuf};

use crate::bots;
use crate::bots::config::MAIN_BOT_ID;
use crate::json::{self, Json};
use crate::supervisor::paths;

use super::SetupError;
use super::state::{self, set_entry};

pub struct WorkspaceOutcome {
    pub canonical: PathBuf,
    pub policy_path: PathBuf,
    pub bot_updated: bool,
}

impl WorkspaceOutcome {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            (
                "workspace",
                Json::string(self.canonical.to_string_lossy().to_string()),
            ),
            (
                "policy_path",
                Json::string(self.policy_path.to_string_lossy().to_string()),
            ),
            ("bot_workspace_updated", Json::from(self.bot_updated)),
        ])
    }
}

pub fn set_workspace(app_data: &Path, raw: &str) -> Result<WorkspaceOutcome, SetupError> {
    let canonical = validate_workspace(raw)?;
    let policy_path = write_policy(app_data, &canonical)?;
    let bot_updated = patch_bot_workspace(app_data, &canonical)?;
    let canonical_text = canonical.to_string_lossy().to_string();
    state::update_marker(app_data, vec![("workspace", Json::string(canonical_text))])?;
    Ok(WorkspaceOutcome {
        canonical,
        policy_path,
        bot_updated,
    })
}

fn validate_workspace(raw: &str) -> Result<PathBuf, SetupError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(SetupError::invalid(
            "workspace_missing",
            "a workspace path is required",
        ));
    }
    let path = Path::new(trimmed);
    if !path.is_absolute() {
        return Err(SetupError::invalid(
            "workspace_not_absolute",
            format!("workspace {} must be an absolute path", path.display()),
        ));
    }
    let canonical = std::fs::canonicalize(path).map_err(|error| {
        SetupError::invalid(
            "workspace_missing",
            format!("workspace {} is not accessible: {error}", path.display()),
        )
    })?;
    if !canonical.is_dir() {
        return Err(SetupError::invalid(
            "workspace_not_directory",
            format!("workspace {} is not a directory", canonical.display()),
        ));
    }
    probe_read_write(&canonical)?;
    Ok(canonical)
}

fn probe_read_write(path: &Path) -> Result<(), SetupError> {
    std::fs::read_dir(path).map_err(|error| {
        SetupError::invalid(
            "workspace_not_readable",
            format!("workspace {} cannot be read: {error}", path.display()),
        )
    })?;
    let probe = path.join(format!(".hutch-setup-probe-{}", std::process::id()));
    let written = std::fs::File::create(&probe).and_then(|mut file| {
        file.write_all(b"hutch setup probe\n")?;
        file.sync_all()
    });
    let _ = std::fs::remove_file(&probe);
    written.map_err(|error| {
        SetupError::invalid(
            "workspace_not_writable",
            format!("workspace {} is not writable: {error}", path.display()),
        )
    })
}

fn write_policy(app_data: &Path, canonical: &Path) -> Result<PathBuf, SetupError> {
    let path = app_data.join("policy").join("policy.json");
    let existing = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| json::parse(&text).ok());
    let workspace = canonical.to_string_lossy().to_string();
    let document = policy_document(existing, &workspace);
    paths::write_atomic(&path, &format!("{document}\n")).map_err(|error| {
        SetupError::unavailable(
            "workspace_not_stored",
            format!("cannot write {}: {error}", path.display()),
        )
    })?;
    Ok(path)
}

fn policy_document(existing: Option<Json>, workspace: &str) -> Json {
    let mut entries = existing
        .and_then(|value| match value {
            Json::Object(entries) => Some(entries),
            _ => None,
        })
        .unwrap_or_default();
    set_entry(
        &mut entries,
        "policy_version",
        Json::string(hutch_policy::POLICY_CONFIG_VERSION),
    );
    set_entry(&mut entries, "workspace", Json::string(workspace));
    if !has_key(&entries, "park_ttl_seconds") {
        set_entry(&mut entries, "park_ttl_seconds", Json::from(300));
    }
    if !has_key(&entries, "barred_classes") {
        set_entry(
            &mut entries,
            "barred_classes",
            Json::Array(vec![Json::string("pay"), Json::string("sign")]),
        );
    }
    if !has_key(&entries, "caps") {
        set_entry(&mut entries, "caps", Json::Object(Vec::new()));
    }
    if !has_key(&entries, "profile_by_bot") {
        set_entry(&mut entries, "profile_by_bot", Json::Object(Vec::new()));
    }
    let existing_allowlists = entries
        .iter()
        .find(|(key, _)| key == "allowlists")
        .map(|(_, value)| value.clone());
    let allowlists = with_workspace_allowlist(existing_allowlists.as_ref(), workspace);
    set_entry(&mut entries, "allowlists", allowlists);
    Json::Object(entries)
}

fn has_key(entries: &[(String, Json)], key: &str) -> bool {
    entries.iter().any(|(name, _)| name == key)
}

fn with_workspace_allowlist(existing: Option<&Json>, workspace: &str) -> Json {
    let mut entries = existing
        .and_then(Json::as_object)
        .map(<[(String, Json)]>::to_vec)
        .unwrap_or_default();
    let mut paths = entries
        .iter()
        .find(|(key, _)| key == "paths")
        .and_then(|(_, value)| value.as_array())
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    paths.retain(|entry| entry.get("id").and_then(Json::as_str) != Some("workspace"));
    paths.push(Json::object(vec![
        ("id", Json::string("workspace")),
        ("value", Json::string(workspace)),
        (
            "classes",
            Json::Array(vec![Json::string("read"), Json::string("write")]),
        ),
        ("auto_allow", Json::from(false)),
    ]));
    set_entry(&mut entries, "paths", Json::Array(paths));
    Json::Object(entries)
}

fn patch_bot_workspace(app_data: &Path, canonical: &Path) -> Result<bool, SetupError> {
    let existing = bots::config::load_optional(app_data, MAIN_BOT_ID)
        .map_err(|error| SetupError::invalid("invalid_bot", error))?;
    if existing.is_none() {
        return Ok(false);
    }
    let body = Json::object(vec![(
        "workspace",
        Json::string(canonical.to_string_lossy().to_string()),
    )]);
    bots::patch_from_json(app_data, MAIN_BOT_ID, &body)
        .map_err(|error| SetupError::invalid(error.code, error.message))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_document_preserves_unrelated_keys_and_allowlist_entries() {
        let existing = json::parse(
            r#"{"caps":{"per_day_usd":2.0},"note":"keep","allowlists":{"domains":[{"id":"d","value":"example.com"}],"paths":[{"id":"workspace","value":"/old"},{"id":"docs","value":"/docs"}]}}"#,
        )
        .expect("json");
        let document = policy_document(Some(existing), "/new/workspace");
        assert_eq!(
            document.get("workspace").and_then(Json::as_str),
            Some("/new/workspace")
        );
        assert_eq!(document.get("note").and_then(Json::as_str), Some("keep"));
        assert!(
            document
                .get("caps")
                .and_then(|caps| caps.get("per_day_usd"))
                .is_some()
        );
        let allowlists = document.get("allowlists").expect("allowlists");
        assert!(allowlists.get("domains").is_some());
        let paths = allowlists
            .get("paths")
            .and_then(Json::as_array)
            .expect("paths");
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[1].get("id").and_then(Json::as_str), Some("workspace"));
        assert_eq!(
            paths[1].get("value").and_then(Json::as_str),
            Some("/new/workspace")
        );
    }

    #[test]
    fn missing_and_non_directory_paths_are_rejected() {
        let missing = validate_workspace("/definitely/not/a/hutch/dir").expect_err("missing");
        assert_eq!(missing.code, "workspace_missing");
        let file = tempfile_path("file");
        std::fs::write(&file, b"x").expect("write");
        let rejected = validate_workspace(file.to_str().expect("utf8")).expect_err("file");
        assert_eq!(rejected.code, "workspace_not_directory");
        let _ = std::fs::remove_file(file);
    }

    fn tempfile_path(suffix: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "hutch-setup-workspace-{}-{suffix}",
            std::process::id()
        ))
    }
}
