//! The plugin publisher keys the person trusts, kept by Hutch in
//! `<app-data>/plugins/trust.json` and written into ZeroClaw's config as
//! `trusted_publisher_keys`. Only public keys are kept. A file that does not
//! parse trusts nobody, so ZeroClaw refuses every plugin.
//!
//! Hutch never holds a private signing key. The person who signs plugins
//! keeps theirs on their own machine and adds the public half here.

use std::path::{Path, PathBuf};

use crate::json::{self, Json};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedKey {
    pub publisher_key: String,
    pub label: String,
    pub added_at: String,
}

pub fn path(app_data: &Path) -> PathBuf {
    app_data.join("plugins").join("trust.json")
}

/// An Ed25519 public key as ZeroClaw writes it: 64 hex characters.
pub fn normalize(key: &str) -> Result<String, String> {
    let key = key.trim().to_ascii_lowercase();
    if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("publisher_key must be 64 hexadecimal characters".to_string());
    }
    Ok(key)
}

pub fn load(app_data: &Path) -> Vec<TrustedKey> {
    let Ok(text) = std::fs::read_to_string(path(app_data)) else {
        return Vec::new();
    };
    let Ok(value) = json::parse(&text) else {
        return Vec::new();
    };
    let entries = value.get("keys").and_then(Json::as_array).unwrap_or(&[]);
    let mut keys = Vec::new();
    for entry in entries {
        let text = |name: &str| {
            entry
                .get(name)
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string()
        };
        match normalize(&text("publisher_key")) {
            Ok(publisher_key) => keys.push(TrustedKey {
                publisher_key,
                label: text("label"),
                added_at: text("added_at"),
            }),
            // One bad entry makes the whole list untrustworthy.
            Err(_) => return Vec::new(),
        }
    }
    keys
}

pub fn public_keys(app_data: &Path) -> Vec<String> {
    load(app_data)
        .into_iter()
        .map(|key| key.publisher_key)
        .collect()
}

fn save(app_data: &Path, keys: &[TrustedKey]) -> Result<(), String> {
    let list = keys
        .iter()
        .map(|key| {
            Json::object(vec![
                ("publisher_key", Json::string(&key.publisher_key)),
                ("label", Json::string(&key.label)),
                ("added_at", Json::string(&key.added_at)),
            ])
        })
        .collect();
    let document = Json::object(vec![
        (
            "schema_version",
            Json::string(crate::versions::PLUGIN_TRUST_VERSION),
        ),
        ("keys", Json::array(list)),
    ]);
    let target = path(app_data);
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    crate::supervisor::paths::write_atomic(&target, &document.to_string())
        .map_err(|e| e.to_string())
}

pub fn to_json(keys: &[TrustedKey]) -> Json {
    Json::array(
        keys.iter()
            .map(|key| {
                Json::object(vec![
                    ("publisher_key", Json::string(&key.publisher_key)),
                    ("label", Json::string(&key.label)),
                    ("added_at", Json::string(&key.added_at)),
                ])
            })
            .collect(),
    )
}

pub fn add(app_data: &Path, key: &str, label: &str) -> Result<Vec<TrustedKey>, String> {
    let publisher_key = normalize(key)?;
    let mut keys = load(app_data);
    if !keys.iter().any(|k| k.publisher_key == publisher_key) {
        keys.push(TrustedKey {
            publisher_key,
            label: label.chars().take(120).collect(),
            added_at: crate::time::now_rfc3339(),
        });
        save(app_data, &keys)?;
    }
    Ok(keys)
}

pub fn remove(app_data: &Path, key: &str) -> Result<Vec<TrustedKey>, String> {
    let publisher_key = normalize(key)?;
    let mut keys = load(app_data);
    keys.retain(|k| k.publisher_key != publisher_key);
    save(app_data, &keys)?;
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hutch-trust-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn keys_are_added_once_and_removed() {
        let app = dir("add");
        let key = "AB".repeat(32);
        assert_eq!(add(&app, &key, "Kevin").unwrap().len(), 1);
        assert_eq!(add(&app, &key, "again").unwrap().len(), 1);
        assert_eq!(public_keys(&app), vec!["ab".repeat(32)]);
        assert!(remove(&app, &key).unwrap().is_empty());
        assert!(add(&app, "not-a-key", "x").is_err());
        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn a_damaged_list_trusts_nobody() {
        let app = dir("bad");
        std::fs::create_dir_all(app.join("plugins")).unwrap();
        let text = format!(
            r#"{{"keys":[{{"publisher_key":"{}"}},{{"publisher_key":"zz"}}]}}"#,
            "ab".repeat(32)
        );
        std::fs::write(path(&app), text).unwrap();
        assert!(public_keys(&app).is_empty());
        std::fs::write(path(&app), "not json").unwrap();
        assert!(public_keys(&app).is_empty());
        let _ = std::fs::remove_dir_all(&app);
    }
}
