use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use crate::{keychain, setup};

pub const CONFIRMATION: &str = "DELETE EVERYTHING";

pub fn delete_app_data(app_data: &Path) -> Result<Value, String> {
    let workspace = setup::read_workspace(app_data);
    let refs = collect_keychain_refs(app_data)?;
    let removed = remove_contents(app_data)?;
    let mut removed_keys = Vec::new();
    for reference in refs {
        if keychain::remove(&reference)? {
            removed_keys.push(reference);
        }
    }
    Ok(json!({
        "deleted": true,
        "app_data": app_data.to_string_lossy(),
        "removed": removed,
        "keys_removed": removed_keys,
        "left": {
            "workspace": workspace,
            "note": "Workspace files, exports outside the Hutch app-data folder, and unrelated OS keychain entries were left untouched.",
        },
        "status": setup::status(app_data),
    }))
}

fn collect_keychain_refs(app_data: &Path) -> Result<BTreeSet<String>, String> {
    let mut refs = BTreeSet::new();
    if let Some(provider) = setup::load_marker(app_data)
        .get("provider")
        .and_then(Value::as_str)
    {
        refs.insert(keychain::reference(provider));
    }
    collect_subscription_refs(&app_data.join("subscriptions"), &mut refs)?;
    let directory = setup::providers_dir(app_data);
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(refs),
        Err(error) => return Err(format!("cannot read {}: {error}", directory.display())),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) != Some("json") {
            continue;
        }
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))?;
        collect_from_provider(&value, &mut refs);
    }
    Ok(refs)
}

fn collect_subscription_refs(dir: &Path, refs: &mut BTreeSet<String>) -> Result<(), String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("cannot read {}: {error}", dir.display())),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) != Some("json") {
            continue;
        }
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))?;
        if let Some(reference) = value
            .get("key_ref")
            .and_then(Value::as_str)
            .filter(|value| value.starts_with("keychain:"))
        {
            refs.insert(reference.to_string());
            continue;
        }
        if let Some(provider) = value
            .get("provider")
            .and_then(Value::as_str)
            .filter(|value| {
                !value.is_empty()
                    && value
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
            })
        {
            refs.insert(keychain::reference(provider));
        }
    }
    Ok(())
}

fn collect_from_provider(record: &Value, refs: &mut BTreeSet<String>) {
    if let Some(reference) = record
        .pointer("/provider/auth/credential_ref")
        .and_then(Value::as_str)
        .filter(|value| value.starts_with("keychain:"))
    {
        refs.insert(reference.to_string());
    }
    if let Some(items) = record.get("bot_keys").and_then(Value::as_array) {
        for item in items {
            if let Some(reference) = item
                .get("key_ref")
                .and_then(Value::as_str)
                .filter(|value| value.starts_with("keychain:"))
            {
                refs.insert(reference.to_string());
            }
        }
    }
}

fn remove_contents(app_data: &Path) -> Result<Vec<String>, String> {
    let entries = match fs::read_dir(app_data) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", app_data.display())),
    };
    let mut paths: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    let mut removed = Vec::new();
    for path in paths {
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("entry")
            .to_string();
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("cannot inspect {}: {error}", path.display()))?;
        if metadata.is_dir() {
            fs::remove_dir_all(&path)
                .map_err(|error| format!("cannot remove {}: {error}", path.display()))?;
        } else {
            fs::remove_file(&path)
                .map_err(|error| format!("cannot remove {}: {error}", path.display()))?;
        }
        removed.push(name);
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hutch-settings-delete-{name}-{}-{}",
            std::process::id(),
            crate::setup::now_unix()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    #[test]
    fn collects_subscription_key_refs_for_chatgpt_and_plan_keys() {
        let dir = scratch("subscriptions");
        fs::create_dir_all(dir.join("subscriptions")).expect("subscriptions dir");
        fs::write(
            dir.join("subscriptions/chatgpt.json"),
            r#"{"provider":"chatgpt"}"#,
        )
        .expect("chatgpt record");
        fs::write(
            dir.join("subscriptions/opencode-go.json"),
            r#"{"provider":"opencode-go","key_ref":"keychain:hutch/opencode-go"}"#,
        )
        .expect("plan record");
        let refs = collect_keychain_refs(&dir).expect("refs");
        assert!(refs.contains(&keychain::reference("chatgpt")));
        assert!(refs.contains("keychain:hutch/opencode-go"));
        let _ = fs::remove_dir_all(&dir);
    }
}
