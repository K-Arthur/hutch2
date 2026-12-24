//! Feed instructions: the text that tells Hutch what to look for.
//!
//! The daemon owns the text and its history under `<app-data>/feed/versions/`.
//! Every save is one immutable version file and the newest version is the
//! current text, so there is no second copy to fall out of step. Nothing here
//! calls a model or runs on a schedule: acting on the instructions is a later
//! slice. Unreadable files are reported, never skipped.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::json::{self, Json};
use crate::time::{now_rfc3339, unix_millis};

pub const MAX_CONTENT_BYTES: usize = 16 * 1024;
pub const MAX_LABEL_CHARS: usize = 80;
const DEFAULT_LABEL: &str = "Saved";
const ID_PREFIX: &str = "v-";

/// Serialises writers so two saves in one millisecond cannot share an id.
static WRITE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub id: String,
    pub label: String,
    pub saved_at: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedError {
    Invalid(String),
    VersionNotFound(String),
    Store(String),
}

impl FeedError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Invalid(_) => "invalid_instructions",
            Self::VersionNotFound(_) => "version_not_found",
            Self::Store(_) => "feed_store_error",
        }
    }

    pub fn status(&self) -> u16 {
        match self {
            Self::Invalid(_) => 400,
            Self::VersionNotFound(_) => 404,
            Self::Store(_) => 500,
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Self::Invalid(text) | Self::VersionNotFound(text) | Self::Store(text) => text,
        }
    }
}

/// All saved versions, newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub versions: Vec<Version>,
}

impl Snapshot {
    pub fn exists(&self) -> bool {
        !self.versions.is_empty()
    }

    pub fn content(&self) -> &str {
        self.versions.first().map_or("", |v| v.content.as_str())
    }

    pub fn updated_at(&self) -> Option<&str> {
        self.versions.first().map(|v| v.saved_at.as_str())
    }

    /// `changed` is present on write responses only.
    pub fn to_json(&self, changed: Option<bool>) -> Json {
        let versions = self
            .versions
            .iter()
            .map(|v| {
                Json::object(vec![
                    ("id", Json::string(&v.id)),
                    ("label", Json::string(&v.label)),
                    ("saved_at", Json::string(&v.saved_at)),
                ])
            })
            .collect();
        let mut entries = vec![
            ("exists", Json::Bool(self.exists())),
            ("content", Json::string(self.content())),
            (
                "updated_at",
                self.updated_at().map_or(Json::Null, Json::string),
            ),
            ("versions", Json::array(versions)),
        ];
        if let Some(changed) = changed {
            entries.push(("changed", Json::Bool(changed)));
        }
        Json::object(entries)
    }
}

fn versions_dir(app_data: &Path) -> PathBuf {
    app_data.join("feed").join("versions")
}

fn store_error(context: &str, error: impl std::fmt::Display) -> FeedError {
    FeedError::Store(format!("{context}: {error}"))
}

pub fn load(app_data: &Path) -> Result<Snapshot, FeedError> {
    let dir = versions_dir(app_data);
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Snapshot {
                versions: Vec::new(),
            });
        }
        Err(error) => return Err(store_error("cannot read the feed store", error)),
    };
    let mut versions = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|error| store_error("cannot list the feed store", error))?
            .path();
        if is_version_file(&path) {
            versions.push(read_version(&path)?);
        }
    }
    versions.sort_by(|a, b| b.id.cmp(&a.id));
    Ok(Snapshot { versions })
}

fn is_version_file(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.starts_with(ID_PREFIX) && name.ends_with(".json")
}

fn read_version(path: &Path) -> Result<Version, FeedError> {
    // Name the file, not the directory: the message reaches the UI.
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let text =
        fs::read_to_string(path).map_err(|e| store_error(&format!("cannot read {name}"), e))?;
    let value =
        json::parse(&text).map_err(|e| store_error(&format!("{name} is not valid JSON"), e))?;
    let field = |key: &str| {
        value
            .get(key)
            .and_then(Json::as_str)
            .map(str::to_string)
            .ok_or_else(|| FeedError::Store(format!("{name} is missing text field `{key}`")))
    };
    Ok(Version {
        id: field("id")?,
        label: field("label")?,
        saved_at: field("saved_at")?,
        content: field("content")?,
    })
}

fn validate_content(content: &str) -> Result<(), FeedError> {
    if content.len() > MAX_CONTENT_BYTES {
        return Err(FeedError::Invalid(format!(
            "instructions are {} bytes; the limit is {MAX_CONTENT_BYTES}",
            content.len()
        )));
    }
    if content.contains('\0') {
        return Err(FeedError::Invalid(
            "instructions must be plain text".to_string(),
        ));
    }
    Ok(())
}

fn clean_label(label: Option<&str>) -> Result<String, FeedError> {
    let label = label.map(str::trim).unwrap_or("");
    if label.chars().count() > MAX_LABEL_CHARS {
        return Err(FeedError::Invalid(format!(
            "label is longer than {MAX_LABEL_CHARS} characters"
        )));
    }
    if label.chars().any(char::is_control) {
        return Err(FeedError::Invalid(
            "label must be a single line of text".to_string(),
        ));
    }
    Ok(if label.is_empty() {
        DEFAULT_LABEL
    } else {
        label
    }
    .to_string())
}

/// Saves `content` as the new current text. Identical text is not a change and
/// adds no version, so a repeated save is harmless.
pub fn save(
    app_data: &Path,
    content: &str,
    label: Option<&str>,
) -> Result<(Snapshot, bool), FeedError> {
    validate_content(content)?;
    let label = clean_label(label)?;
    let _guard = WRITE_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    write_new_version(app_data, content, &label)
}

/// Makes an earlier version current again by saving its text as a new version.
pub fn restore(app_data: &Path, version_id: &str) -> Result<(Snapshot, bool), FeedError> {
    let _guard = WRITE_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let snapshot = load(app_data)?;
    let Some(original) = snapshot.versions.iter().find(|v| v.id == version_id) else {
        return Err(FeedError::VersionNotFound(format!(
            "no saved version {version_id:?}"
        )));
    };
    let label: String = format!("Restored: {}", original.label)
        .chars()
        .take(MAX_LABEL_CHARS)
        .collect();
    let content = original.content.clone();
    write_new_version(app_data, &content, &label)
}

fn write_new_version(
    app_data: &Path,
    content: &str,
    label: &str,
) -> Result<(Snapshot, bool), FeedError> {
    let current = load(app_data)?;
    if current.exists() && current.content() == content {
        return Ok((current, false));
    }
    let dir = versions_dir(app_data);
    fs::create_dir_all(&dir).map_err(|e| store_error("cannot create the feed store", e))?;
    let id = next_id(&dir, current.versions.first().map(|v| v.id.as_str()));
    let record = Json::object(vec![
        ("id", Json::string(&id)),
        ("label", Json::string(label)),
        ("saved_at", Json::string(now_rfc3339())),
        ("content", Json::string(content)),
    ]);
    write_atomic(&dir, &id, &record.to_string())?;
    Ok((load(app_data)?, true))
}

/// Ids are `v-` plus 13 digits of epoch milliseconds, so they sort by time. If
/// the clock repeats or steps back the id still moves past the newest one.
fn next_id(dir: &Path, newest: Option<&str>) -> String {
    let mut millis = unix_millis();
    if let Some(prior) = newest
        .and_then(|id| id.strip_prefix(ID_PREFIX))
        .and_then(|digits| digits.parse::<u128>().ok())
    {
        millis = millis.max(prior + 1);
    }
    loop {
        let id = format!("{ID_PREFIX}{millis:013}");
        if !dir.join(format!("{id}.json")).exists() {
            return id;
        }
        millis += 1;
    }
}

fn write_atomic(dir: &Path, id: &str, body: &str) -> Result<(), FeedError> {
    let temp = dir.join(format!(".{id}.tmp"));
    let target = dir.join(format!("{id}.json"));
    let mut file =
        fs::File::create(&temp).map_err(|e| store_error("cannot write the feed store", e))?;
    file.write_all(body.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|e| store_error("cannot write the feed store", e))?;
    fs::rename(&temp, &target).map_err(|e| store_error("cannot publish the saved version", e))
}

#[cfg(test)]
mod tests;
