//! Atomic private JSON files under `<app-data>/mail/`. Secrets never enter
//! these files; only keychain references and non-secret account facts do.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::json::{self, Json};

use super::types::{MailError, MailResult};

static ID_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn mail_dir(app_data: &Path) -> PathBuf {
    app_data.join("mail")
}

pub fn accounts_path(app_data: &Path) -> PathBuf {
    mail_dir(app_data).join("accounts.json")
}

pub fn drafts_path(app_data: &Path) -> PathBuf {
    mail_dir(app_data).join("drafts.json")
}

pub fn sends_path(app_data: &Path) -> PathBuf {
    mail_dir(app_data).join("sends.json")
}

pub fn actions_path(app_data: &Path) -> PathBuf {
    mail_dir(app_data).join("actions.json")
}

pub fn attachments_dir(app_data: &Path) -> PathBuf {
    mail_dir(app_data).join("attachments")
}

pub fn load_list(app_data: &Path, name: &str) -> MailResult<(Vec<Json>, Option<String>)> {
    let path = mail_dir(app_data).join(name);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(default_list(name));
        }
        Err(error) => {
            return Err(store_error(format!(
                "cannot read {}: {error}",
                path.display()
            )));
        }
    };
    let value = json::parse(&text)
        .map_err(|error| store_error(format!("{} is not valid JSON: {error}", path.display())))?;
    if let Some(items) = value.as_array() {
        return Ok((items.to_vec(), None));
    }
    if let Some(items) = value.get("accounts").and_then(Json::as_array)
        && name == "accounts.json"
    {
        let default_id = value
            .get("default_account_id")
            .and_then(Json::as_str)
            .map(str::to_string);
        return Ok((items.to_vec(), default_id));
    }
    for key in ["drafts", "sends", "actions"] {
        if let Some(items) = value.get(key).and_then(Json::as_array) {
            return Ok((items.to_vec(), None));
        }
    }
    Err(store_error(format!(
        "{} must be a JSON object with a list",
        path.display()
    )))
}

fn default_list(name: &str) -> (Vec<Json>, Option<String>) {
    let _ = name;
    (Vec::new(), None)
}

pub fn save_list(
    app_data: &Path,
    name: &str,
    key: &str,
    items: &[Json],
    extra: Vec<(&str, Json)>,
) -> MailResult<()> {
    let path = mail_dir(app_data).join(name);
    let mut entries = vec![
        ("version".to_string(), Json::from(1)),
        (key.to_string(), Json::Array(items.to_vec())),
    ];
    for (name, value) in extra {
        entries.push((name.to_string(), value));
    }
    write_private_json(&path, &Json::Object(entries))
}

pub fn load_object(app_data: &Path, name: &str) -> MailResult<Json> {
    let path = mail_dir(app_data).join(name);
    match fs::read_to_string(&path) {
        Ok(text) => json::parse(&text)
            .map_err(|error| store_error(format!("{} is not valid JSON: {error}", path.display()))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(Json::object(vec![("version", Json::from(1))]))
        }
        Err(error) => Err(store_error(format!(
            "cannot read {}: {error}",
            path.display()
        ))),
    }
}

pub fn write_private_json(path: &Path, value: &Json) -> MailResult<()> {
    let text = format!("{value}\n");
    write_private(path, text.as_bytes())
}

pub fn write_private(path: &Path, bytes: &[u8]) -> MailResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| store_error(format!("cannot create {}: {error}", parent.display())))?;
        restrict(parent, 0o700)?;
    }
    let temp = path.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        ID_COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&temp)
        .map_err(|error| store_error(format!("cannot write {}: {error}", temp.display())))?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| store_error(format!("cannot write {}: {error}", temp.display())))?;
    fs::rename(&temp, path)
        .map_err(|error| store_error(format!("cannot finish {}: {error}", path.display())))?;
    restrict(path, 0o600)
}

fn restrict(path: &Path, mode: u32) -> MailResult<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).map_err(|error| {
            store_error(format!(
                "cannot restrict {} permissions: {error}",
                path.display()
            ))
        })?;
    }
    #[cfg(not(unix))]
    let _ = (path, mode);
    Ok(())
}

pub fn new_id(prefix: &str) -> String {
    let millis = crate::time::unix_millis();
    let counter = ID_COUNTER.fetch_add(1, Ordering::SeqCst);
    format!("{prefix}-{millis}-{counter}")
}

pub fn store_error(message: impl Into<String>) -> MailError {
    MailError::new(503, "store_unavailable", message)
}

pub fn find_item<'a>(items: &'a [Json], key: &str, value: &str) -> Option<&'a Json> {
    items
        .iter()
        .find(|item| item.get(key).and_then(Json::as_str) == Some(value))
}

pub fn find_item_mut<'a>(items: &'a mut [Json], key: &str, value: &str) -> Option<&'a mut Json> {
    items
        .iter_mut()
        .find(|item| item.get(key).and_then(Json::as_str) == Some(value))
}
