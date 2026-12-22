//! End-to-end encrypted sync bundles: settings, assistant configs, skill
//! library and the transcript index. The server holds only opaque ciphertext.

use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::store::Store;
use crate::supervisor::paths;

use super::crypto;
use super::model::Entitlement;
use super::store::{AccountError, AccountStore};
use super::sync_filter;
use super::{Link, client};

const MAX_FILES: usize = 1024;
const MAX_FILE_BYTES: usize = 512 * 1024;
const MAX_BUNDLE_BYTES: usize = 640 * 1024;

const ROOT_FILES: &[&str] = &[
    "router.json",
    "policy/policy.json",
    "desktop/preferences.json",
    "desktop/approvals-settings.json",
    "desktop/onboarding.json",
    "channels/config.json",
];
const SYNC_DIRS: &[&str] = &["bots", "skills", "providers"];

pub fn collect_bundle(app_data: &Path) -> Result<Json, String> {
    let mut files: Vec<(String, String)> = Vec::new();
    let mut total = 0usize;
    for relative in ROOT_FILES {
        if let Some((path, hex)) = read_entry(app_data, relative)? {
            total += path.len() + hex.len() / 2;
            files.push((path, hex));
        }
    }
    for directory in SYNC_DIRS {
        collect_directory(app_data, &app_data.join(directory), &mut files, &mut total)?;
    }
    let index = transcript_index(app_data)?;
    let entries = files
        .into_iter()
        .map(|(path, content_hex)| {
            Json::object(vec![
                ("path", Json::string(path)),
                ("content_hex", Json::string(content_hex)),
            ])
        })
        .collect();
    let bundle = Json::object(vec![
        ("version", Json::from(1)),
        ("files", Json::Array(entries)),
        ("transcript_index", Json::Array(index)),
    ]);
    let text = bundle.to_string();
    if text.len() > MAX_BUNDLE_BYTES {
        return Err(format!(
            "the sync bundle is {0} bytes, over the {MAX_BUNDLE_BYTES}-byte cap; large files stay local",
            text.len()
        ));
    }
    Ok(bundle)
}

fn collect_directory(
    app_data: &Path,
    directory: &Path,
    files: &mut Vec<(String, String)>,
    total: &mut usize,
) -> Result<(), String> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("cannot read {}: {error}", directory.display())),
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_dir() {
            collect_directory(app_data, &path, files, total)?;
            continue;
        }
        if !metadata.is_file() {
            continue;
        }
        if files.len() >= MAX_FILES {
            return Err(format!("the sync bundle exceeds {MAX_FILES} files"));
        }
        let relative = path
            .strip_prefix(app_data)
            .map_err(|_| "a sync file escaped app data".to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        let bytes =
            std::fs::read(&path).map_err(|error| format!("cannot read {relative}: {error}"))?;
        if bytes.len() > MAX_FILE_BYTES {
            continue;
        }
        *total += relative.len() + bytes.len();
        if *total > MAX_BUNDLE_BYTES {
            return Err("the sync bundle exceeds its size cap".to_string());
        }
        let filtered = sync_filter::sanitize_file(&relative, &bytes);
        files.push((relative, crypto::encode_hex(&filtered)));
    }
    Ok(())
}

fn read_entry(app_data: &Path, relative: &str) -> Result<Option<(String, String)>, String> {
    let path = app_data.join(relative);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read {relative}: {error}")),
    };
    if bytes.len() > MAX_FILE_BYTES {
        return Ok(None);
    }
    let filtered = sync_filter::sanitize_file(relative, &bytes);
    Ok(Some((relative.to_string(), crypto::encode_hex(&filtered))))
}

fn transcript_index(app_data: &Path) -> Result<Vec<Json>, String> {
    let path = paths::transcript_path(app_data);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let store = Store::open(path).map_err(|error| error.to_string())?;
    let runs = store.runs().map_err(|error| error.to_string())?;
    Ok(runs
        .iter()
        .map(|run| {
            Json::object(vec![
                ("id", Json::string(&run.run_id)),
                ("bot_id", Json::string(&run.bot_id)),
                ("state", Json::string(run.state)),
                ("created_at", Json::string(&run.created_at)),
                ("model", run.model.clone().into()),
                ("provider", run.provider.clone().into()),
                ("prompt", Json::string(&run.prompt)),
            ])
        })
        .collect())
}

pub fn apply_bundle(app_data: &Path, bundle: &Json) -> Result<(usize, usize), String> {
    if bundle.get("version").and_then(Json::as_u64) != Some(1) {
        return Err("the sync bundle version is not supported".to_string());
    }
    let files = bundle
        .get("files")
        .and_then(Json::as_array)
        .ok_or_else(|| "the sync bundle has no files list".to_string())?;
    if files.len() > MAX_FILES {
        return Err("the sync bundle has too many files".to_string());
    }
    let mut written = 0usize;
    let mut total = 0usize;
    for entry in files {
        let relative = entry
            .get("path")
            .and_then(Json::as_str)
            .ok_or_else(|| "a sync file has no path".to_string())?;
        if !safe_path(relative) {
            return Err(format!("the sync bundle path {relative} is not allowed"));
        }
        let hex = entry
            .get("content_hex")
            .and_then(Json::as_str)
            .ok_or_else(|| "a sync file has no content".to_string())?;
        let bytes =
            crypto::decode_hex(hex).map_err(|_| "a sync file content is malformed".to_string())?;
        if bytes.len() > MAX_FILE_BYTES {
            return Err("a sync file exceeds the per-file cap".to_string());
        }
        total += relative.len() + bytes.len();
        if total > MAX_BUNDLE_BYTES {
            return Err("the sync bundle exceeds its size cap".to_string());
        }
        let target = app_data.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create sync directory: {error}"))?;
        }
        std::fs::write(&target, &bytes)
            .map_err(|error| format!("cannot write synced file {relative}: {error}"))?;
        written += 1;
    }
    let index = bundle
        .get("transcript_index")
        .and_then(Json::as_array)
        .map(|items| Json::Array(items.to_vec()))
        .unwrap_or_else(|| Json::Array(Vec::new()));
    let index_count = index.as_array().map(|items| items.len()).unwrap_or(0);
    let index_path = app_data.join("transcript").join("sync_index.json");
    if let Some(parent) = index_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create transcript index directory: {error}"))?;
    }
    std::fs::write(&index_path, Json::object(vec![("runs", index)]).to_string())
        .map_err(|error| format!("cannot write the synced transcript index: {error}"))?;
    Ok((written, index_count))
}

fn safe_path(relative: &str) -> bool {
    if relative.is_empty() || relative.starts_with('/') || relative.contains("..") {
        return false;
    }
    if ROOT_FILES.contains(&relative) {
        return true;
    }
    SYNC_DIRS
        .iter()
        .any(|dir| relative.starts_with(&format!("{dir}/")))
        || relative.starts_with("providers/")
}

pub fn push(
    store: &AccountStore,
    link: &Link,
    entitlement: &Entitlement,
) -> Result<Json, AccountError> {
    if !entitlement.sync_enabled {
        return Err(AccountError::Inactive(
            "Relay + Sync is stopped. Renew to sync; everything local keeps working.".to_string(),
        ));
    }
    // The app-data directory is the parent of the account file directory.
    let app_data = app_data_from_store(store);
    let bundle = collect_bundle(&app_data).map_err(AccountError::Invalid)?;
    let ciphertext = crypto::encrypt(&link.sync_key, bundle.to_string().as_bytes())
        .map_err(AccountError::Invalid)?;
    let response = client::sync_put(
        &link.base_url,
        &link.account_id,
        &link.account_token,
        &ciphertext,
    )
    .map_err(client_error)?;
    Ok(Json::object(vec![
        (
            "pushed",
            Json::Bool(response.get("stored").and_then(Json::as_bool) == Some(true)),
        ),
        ("ciphertext_bytes", Json::from(ciphertext.len() / 2)),
    ]))
}

pub fn pull(
    store: &AccountStore,
    link: &Link,
    entitlement: &Entitlement,
) -> Result<Json, AccountError> {
    if !entitlement.sync_enabled {
        return Err(AccountError::Inactive(
            "Relay + Sync is stopped. Renew to sync; everything local keeps working.".to_string(),
        ));
    }
    let response = client::sync_get(&link.base_url, &link.account_id, &link.account_token)
        .map_err(client_error)?;
    let ciphertext = response
        .get("ciphertext")
        .and_then(Json::as_str)
        .ok_or_else(|| AccountError::Invalid("the sync response has no ciphertext".to_string()))?;
    let plaintext = crypto::decrypt(&link.sync_key, ciphertext).map_err(AccountError::Invalid)?;
    let text = String::from_utf8(plaintext)
        .map_err(|_| AccountError::Invalid("the sync bundle is not UTF-8".to_string()))?;
    let bundle = json::parse(&text)
        .map_err(|_| AccountError::Invalid("the sync bundle is not valid JSON".to_string()))?;
    let app_data = app_data_from_store(store);
    let (files, index) = apply_bundle(&app_data, &bundle).map_err(AccountError::Invalid)?;
    Ok(Json::object(vec![
        ("pulled", Json::Bool(true)),
        ("files_applied", Json::from(files)),
        ("transcript_index_entries", Json::from(index)),
    ]))
}

fn app_data_from_store(store: &AccountStore) -> PathBuf {
    // `account/account.json` lives under app data; the store exposes the root
    // through `app_data()` to avoid path guessing here.
    store.app_data().to_path_buf()
}

fn client_error(error: client::ClientError) -> AccountError {
    if error.code == "subscription_inactive" {
        return AccountError::Inactive(error.message);
    }
    if error.code == "household_limit_reached" {
        return AccountError::HouseholdLimit(error.message);
    }
    if error.status == 503 {
        return AccountError::Unavailable(error.message);
    }
    AccountError::Client {
        status: error.status,
        code: error.code,
        message: error.message,
    }
}
