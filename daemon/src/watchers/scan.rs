use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::json::Json;
use crate::sha256::{sha256_file, sha256_hex};

use super::config::{SourceKind, WatchSource};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotItem {
    pub fingerprint: String,
    pub path: String,
}

pub type Snapshot = BTreeMap<String, SnapshotItem>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub kind: &'static str,
    pub item_id: String,
    pub path: String,
    pub fingerprint_before: Option<String>,
    pub fingerprint_after: Option<String>,
}

impl Change {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("change", Json::string(self.kind)),
            ("item_id", Json::string(&self.item_id)),
            ("path", Json::string(&self.path)),
            (
                "fingerprint_before",
                Json::from(self.fingerprint_before.clone()),
            ),
            (
                "fingerprint_after",
                Json::from(self.fingerprint_after.clone()),
            ),
        ])
    }
}

pub fn scan(source: &WatchSource) -> Result<Snapshot, String> {
    match source.kind {
        SourceKind::Mail | SourceKind::Folder => scan_tree(&source.path),
        SourceKind::Calendar => scan_calendar(&source.path),
    }
}

pub fn snapshot_json(snapshot: &Snapshot) -> Json {
    let entries = snapshot
        .iter()
        .map(|(id, item)| {
            (
                id.clone(),
                Json::object(vec![
                    ("fingerprint", Json::string(&item.fingerprint)),
                    ("path", Json::string(&item.path)),
                ]),
            )
        })
        .collect();
    Json::Object(entries)
}

pub fn snapshot_from_json(value: &Json) -> Result<Snapshot, String> {
    let entries = value
        .as_object()
        .ok_or_else(|| "watch snapshot must be an object".to_string())?;
    let mut snapshot = Snapshot::new();
    for (id, item) in entries {
        let fingerprint = item
            .get("fingerprint")
            .and_then(Json::as_str)
            .ok_or_else(|| format!("snapshot item {id} has no fingerprint"))?
            .to_string();
        let path = item
            .get("path")
            .and_then(Json::as_str)
            .ok_or_else(|| format!("snapshot item {id} has no path"))?
            .to_string();
        snapshot.insert(id.clone(), SnapshotItem { fingerprint, path });
    }
    Ok(snapshot)
}

pub fn snapshot_digest(snapshot: &Snapshot) -> String {
    let mut text = String::new();
    for (id, item) in snapshot {
        text.push_str(id);
        text.push('\0');
        text.push_str(&item.fingerprint);
        text.push('\0');
        text.push_str(&item.path);
        text.push('\n');
    }
    sha256_hex(text.as_bytes())
}

pub fn diff(previous: &Snapshot, current: &Snapshot) -> Vec<Change> {
    let mut changes = Vec::new();
    for (id, item) in current {
        match previous.get(id) {
            None => changes.push(Change {
                kind: "added",
                item_id: id.clone(),
                path: item.path.clone(),
                fingerprint_before: None,
                fingerprint_after: Some(item.fingerprint.clone()),
            }),
            Some(previous) if previous.fingerprint != item.fingerprint => changes.push(Change {
                kind: "modified",
                item_id: id.clone(),
                path: item.path.clone(),
                fingerprint_before: Some(previous.fingerprint.clone()),
                fingerprint_after: Some(item.fingerprint.clone()),
            }),
            Some(_) => {}
        }
    }
    for (id, item) in previous {
        if !current.contains_key(id) {
            changes.push(Change {
                kind: "removed",
                item_id: id.clone(),
                path: item.path.clone(),
                fingerprint_before: Some(item.fingerprint.clone()),
                fingerprint_after: None,
            });
        }
    }
    changes.sort_by(|left, right| {
        left.item_id
            .cmp(&right.item_id)
            .then_with(|| left.kind.cmp(right.kind))
    });
    changes
}

fn scan_tree(root: &Path) -> Result<Snapshot, String> {
    let metadata = std::fs::metadata(root)
        .map_err(|error| format!("cannot read {}: {error}", root.display()))?;
    if !metadata.is_dir() {
        return Err(format!("{} is not a directory", root.display()));
    }
    let mut files = Vec::new();
    collect_files(root, &mut files)?;
    let mut snapshot = Snapshot::new();
    for path in files {
        let relative = path
            .strip_prefix(root)
            .map_err(|error| format!("cannot relativise {}: {error}", path.display()))?;
        let id = relative
            .components()
            .map(|part| part.as_os_str().to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join("/");
        let fingerprint = sha256_file(&path)
            .map_err(|error| format!("cannot hash {}: {error}", path.display()))?;
        snapshot.insert(
            id,
            SnapshotItem {
                fingerprint,
                path: path.to_string_lossy().to_string(),
            },
        );
    }
    Ok(snapshot)
}

fn collect_files(directory: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(directory)
        .map_err(|error| format!("cannot read {}: {error}", directory.display()))?;
    let mut paths = Vec::new();
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("cannot read {}: {error}", directory.display()))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("cannot stat {}: {error}", entry.path().display()))?;
        if file_type.is_symlink() {
            continue;
        }
        paths.push((entry.path(), file_type.is_dir()));
    }
    paths.sort_by(|left, right| left.0.cmp(&right.0));
    for (path, is_dir) in paths {
        if is_dir {
            collect_files(&path, files)?;
        } else if std::fs::symlink_metadata(&path)
            .map(|metadata| metadata.is_file())
            .unwrap_or(false)
        {
            files.push(path);
        }
    }
    Ok(())
}

fn scan_calendar(path: &Path) -> Result<Snapshot, String> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    if !metadata.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let events = parse_events(&text)?;
    let display = path.to_string_lossy().to_string();
    let mut snapshot = Snapshot::new();
    for (uid, fingerprint) in events {
        if snapshot.contains_key(&uid) {
            return Err(format!("calendar lists VEVENT UID {uid} twice"));
        }
        snapshot.insert(
            uid,
            SnapshotItem {
                fingerprint,
                path: display.clone(),
            },
        );
    }
    Ok(snapshot)
}

fn parse_events(text: &str) -> Result<Vec<(String, String)>, String> {
    let lines = unfold(text);
    let mut events = Vec::new();
    let mut inside = false;
    let mut block: Vec<&str> = Vec::new();
    for line in &lines {
        let current = line.as_str();
        if current == "BEGIN:VEVENT" {
            inside = true;
            block.clear();
        } else if current == "END:VEVENT" {
            if !inside {
                return Err("calendar has END:VEVENT without BEGIN:VEVENT".to_string());
            }
            events.push(event_of(&block)?);
            inside = false;
            block.clear();
        } else if inside {
            block.push(current);
        }
    }
    if inside {
        return Err("calendar has an unterminated VEVENT".to_string());
    }
    Ok(events)
}

fn event_of(block: &[&str]) -> Result<(String, String), String> {
    let uid = block
        .iter()
        .find_map(|line| line.strip_prefix("UID:"))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "calendar VEVENT has no UID".to_string())?;
    let joined = block.join("\n");
    Ok((uid.to_string(), sha256_hex(joined.as_bytes())))
}

fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if (line.starts_with(' ') || line.starts_with('\t'))
            && let Some(last) = lines.last_mut()
        {
            last.push_str(&line[1..]);
            continue;
        }
        lines.push(line.to_string());
    }
    lines
}
