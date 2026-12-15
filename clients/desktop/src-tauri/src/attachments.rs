use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::fixtures::{FileExport, FileItem, FileVersion};
use crate::setup;

const INDEX_FILE: &str = "attachments.json";

#[derive(Debug, Clone, Deserialize, Serialize)]
struct Stored {
    file: FileItem,
    #[serde(default)]
    path: String,
    #[serde(default)]
    added_at: String,
}

pub fn attachments_dir(app_data: &Path) -> PathBuf {
    app_data.join("attachments")
}

fn index_path(app_data: &Path) -> PathBuf {
    attachments_dir(app_data).join(INDEX_FILE)
}

fn load(app_data: &Path) -> Result<Vec<Stored>, String> {
    let path = index_path(app_data);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    serde_json::from_str(&text).map_err(|error| format!("cannot read {}: {error}", path.display()))
}

fn save(app_data: &Path, items: &[Stored]) -> Result<(), String> {
    let dir = attachments_dir(app_data);
    fs::create_dir_all(&dir)
        .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    let text = serde_json::to_string_pretty(items)
        .map_err(|error| format!("cannot encode attachments: {error}"))?;
    let path = index_path(app_data);
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, text + "\n")
        .map_err(|error| format!("cannot write {}: {error}", temp.display()))?;
    fs::rename(&temp, &path).map_err(|error| format!("cannot save {}: {error}", path.display()))
}

pub fn list(app_data: &Path) -> Result<Vec<FileItem>, String> {
    Ok(load(app_data)?
        .into_iter()
        .map(|stored| stored.file)
        .collect())
}

pub fn path_for(app_data: &Path, file_id: &str) -> Option<String> {
    load(app_data)
        .ok()?
        .into_iter()
        .find(|stored| stored.file.id == file_id)
        .map(|stored| stored.path)
}

pub fn choose(_app_data: &Path) -> Result<String, String> {
    if let Ok(path) = std::env::var("HUTCH_SELFTEST_ATTACH_PATH")
        && !path.trim().is_empty()
    {
        return Ok(path);
    }
    crate::platform::choose_file()
}

pub fn check(app_data: &Path, input: &str) -> Result<Value, String> {
    let path = PathBuf::from(input.trim());
    if input.trim().is_empty() {
        return Err("Choose a file first.".to_string());
    }
    let metadata =
        fs::metadata(&path).map_err(|error| format!("That file cannot be read: {error}"))?;
    if !metadata.is_file() {
        return Err("That path is not a file.".to_string());
    }
    let canonical = fs::canonicalize(&path).unwrap_or(path.clone());
    let workspace_text = setup::read_workspace(app_data)
        .unwrap_or_else(|| setup::default_workspace().to_string_lossy().to_string());
    let workspace_canonical =
        fs::canonicalize(&workspace_text).unwrap_or_else(|_| PathBuf::from(&workspace_text));
    let inside = canonical.starts_with(&workspace_canonical);
    let name = canonical
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("file")
        .to_string();
    let folder = canonical
        .parent()
        .and_then(|parent| parent.file_name())
        .and_then(|value| value.to_str())
        .unwrap_or("its folder")
        .to_string();
    Ok(json!({
        "path": canonical.to_string_lossy(),
        "name": name,
        "kind": kind_for(&name),
        "size": crate::deliverables::human_size(metadata.len()),
        "bytes": metadata.len(),
        "inside_hutch": inside,
        "needs_confirmation": !inside,
        "folder": folder,
        "workspace": workspace_canonical.to_string_lossy(),
    }))
}

pub fn allow(
    app_data: &Path,
    input: &str,
    chat_id: &str,
    chat_title: &str,
) -> Result<FileItem, String> {
    let info = check(app_data, input)?;
    let canonical = info_text(&info, "path", input);
    let name = info_text(&info, "name", "file");
    let kind = info_text(&info, "kind", "File");
    let size = info_text(&info, "size", "");
    let folder = info_text(&info, "folder", "its folder");
    let mut items = load(app_data)?;
    let existing = items.iter().position(|stored| stored.path == canonical);
    let id = existing
        .map(|index| items[index].file.id.clone())
        .unwrap_or_else(|| {
            format!(
                "attachment-{}-{}",
                now_millis(),
                crate::tasks::records::sanitize(&name)
            )
        });
    let file = stored_file(&id, &name, &kind, &size, &folder, chat_id, chat_title);
    let stored = Stored {
        file: file.clone(),
        path: canonical,
        added_at: crate::files_view::utc_stamp(),
    };
    if let Some(index) = existing {
        items[index] = stored;
    } else {
        items.push(stored);
    }
    save(app_data, &items)?;
    Ok(file)
}

fn info_text(info: &Value, key: &str, default: &str) -> String {
    info.get(key)
        .and_then(Value::as_str)
        .unwrap_or(default)
        .to_string()
}

fn stored_file(
    id: &str,
    name: &str,
    kind: &str,
    size: &str,
    folder: &str,
    chat_id: &str,
    chat_title: &str,
) -> FileItem {
    FileItem {
        id: id.to_string(),
        name: name.to_string(),
        kind: kind.to_string(),
        size: size.to_string(),
        status: "shared".to_string(),
        made_by: "you".to_string(),
        made_by_name: "You".to_string(),
        from_chat_id: chat_id.to_string(),
        from_chat_title: chat_title.to_string(),
        when: "Just now".to_string(),
        filter: "from-you".to_string(),
        summary: format!("Attached by you from {folder}."),
        body: vec![format!(
            "You attached this {kind} file from {folder}; Hutch can read this one file only."
        )],
        columns: Vec::new(),
        rows: Vec::new(),
        sources: format!("Attached by you from {folder}."),
        versions: vec![FileVersion {
            label: "Version 1 - just now".to_string(),
            note: "The file you attached".to_string(),
            current: true,
        }],
        exports: vec![FileExport {
            label: "Original file".to_string(),
            note: "A copy of the file you attached".to_string(),
        }],
        prompt: String::new(),
        source_items: Vec::new(),
        run_id: String::new(),
        chat_id: chat_id.to_string(),
    }
}

fn kind_for(name: &str) -> String {
    let extension = Path::new(name)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    if extension.is_empty() {
        "File".to_string()
    } else {
        extension.to_ascii_uppercase()
    }
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0)
}
