#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use hutch_daemon::vault::{
    CreateInput, ExpiryUpdate, Grant, Owner, SecretKind, UpdateInput, Vault,
};

/// Fixed 256-bit test keys. They are synthetic test material, never real
/// credentials, and exist only for the Vault test suite.
pub const KEY_A: &str = "0123456789abcdeffedcba98765432100123456789abcdeffedcba9876543210";
pub const KEY_B: &str = "1111111111111111111111111111111122222222222222222222222222222222";

pub fn scratch(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "hutch-vault-{name}-{}-{nanos}-{sequence}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("scratch");
    dir
}

pub fn open(app_data: &Path) -> Vault {
    Vault::open_with_master(app_data, KEY_A).expect("open vault")
}

pub fn input(id: &str, kind: SecretKind, value: &str) -> CreateInput {
    CreateInput {
        id: id.to_string(),
        owner: Owner::User,
        label: Some(format!("Label {id}")),
        kind,
        grants: Vec::new(),
        value: value.to_string(),
        expires_at: None,
    }
}

pub fn bot_input(bot: &str, id: &str, value: &str) -> CreateInput {
    CreateInput {
        id: id.to_string(),
        owner: Owner::Bot(bot.to_string()),
        label: None,
        kind: SecretKind::ApiKey,
        grants: Vec::new(),
        value: value.to_string(),
        expires_at: None,
    }
}

pub fn update_value(value: &str) -> UpdateInput {
    UpdateInput {
        label: None,
        value: Some(value.to_string()),
        grants: None,
        expires_at: ExpiryUpdate::Keep,
    }
}

pub fn grants(grants: Vec<Grant>) -> UpdateInput {
    UpdateInput {
        label: None,
        value: None,
        grants: Some(grants),
        expires_at: ExpiryUpdate::Keep,
    }
}

pub fn store_path(app_data: &Path) -> PathBuf {
    app_data.join("vault").join("store.json")
}

pub fn audit_path(app_data: &Path) -> PathBuf {
    app_data.join("vault").join("audit.jsonl")
}
