use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::attachments;
use crate::channel::DaemonClient;
use crate::deliverables;
use crate::fixtures::{FileItem, FileView, FixtureStore};

pub fn list(
    store: &FixtureStore,
    client: Option<&DaemonClient>,
    app_data: &Path,
    filter: &str,
    query: &str,
) -> Result<Vec<FileView>, String> {
    let filter = filter.trim().to_lowercase();
    let query = query.trim().to_lowercase();
    let mut items: Vec<FileItem> = store.file_slice().to_vec();
    items.extend(attachments::list(app_data)?);
    items.extend(deliverables::sync(client, app_data));
    let mut seen = HashSet::new();
    Ok(items
        .into_iter()
        .filter(|item| seen.insert(item.id.clone()))
        .filter(|file| matches_filter(file, &filter))
        .filter(|file| matches_query(file, &query))
        .map(view_of)
        .collect())
}

pub fn get(
    store: &FixtureStore,
    client: Option<&DaemonClient>,
    app_data: &Path,
    file_id: &str,
) -> Result<Option<FileView>, String> {
    if let Some(view) = store
        .file_slice()
        .iter()
        .find(|file| file.id == file_id)
        .cloned()
    {
        return Ok(Some(view_of(view)));
    }
    if let Some(file) = attachments::list(app_data)?
        .into_iter()
        .find(|file| file.id == file_id)
    {
        return Ok(Some(view_of(file)));
    }
    Ok(deliverables::get(client, app_data, file_id).map(view_of))
}

pub fn export(
    store: &FixtureStore,
    client: Option<&DaemonClient>,
    app_data: &Path,
    file_id: &str,
    destination: Option<&str>,
) -> Result<Value, String> {
    let file = store
        .file_slice()
        .iter()
        .find(|file| file.id == file_id)
        .cloned()
        .or_else(|| {
            attachments::list(app_data)
                .ok()
                .and_then(|items| items.into_iter().find(|file| file.id == file_id))
        })
        .or_else(|| deliverables::get(client, app_data, file_id));
    let Some(file) = file else {
        return Err("That file is not available.".to_string());
    };
    let content = export_content(&file, app_data)?;
    export_bytes(&file, &content, destination)
}

fn export_content(file: &FileItem, app_data: &Path) -> Result<Vec<u8>, String> {
    if file.id.starts_with("draft-") {
        let path = deliverables::draft_markdown_path(app_data, &file.id);
        return fs::read(&path).map_err(|error| format!("cannot read {}: {error}", path.display()));
    }
    if file.made_by == "you"
        && let Some(path) = attachments::path_for(app_data, &file.id)
    {
        return fs::read(&path).map_err(|error| format!("cannot read the attached file: {error}"));
    }
    Ok(fixture_text(file).into_bytes())
}

pub fn view_of(file: FileItem) -> FileView {
    let from_chat_href = if file.from_chat_id.is_empty() {
        String::new()
    } else {
        format!("#/chat/{}", file.from_chat_id)
    };
    let run_href = if file.run_id.is_empty() {
        String::new()
    } else {
        format!("#/runs/{}", file.run_id)
    };
    FileView {
        href: format!("#/files/{}", file.id),
        file,
        from_chat_href,
        run_href,
    }
}

fn matches_filter(file: &FileItem, filter: &str) -> bool {
    match filter {
        "" | "all" => true,
        "from-you" => file.made_by == "you",
        other => file.filter == other,
    }
}

fn matches_query(file: &FileItem, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    file.name.to_lowercase().contains(query)
        || file.summary.to_lowercase().contains(query)
        || file.made_by_name.to_lowercase().contains(query)
        || file.from_chat_title.to_lowercase().contains(query)
        || file.prompt.to_lowercase().contains(query)
        || file
            .source_items
            .iter()
            .any(|source| source.label.to_lowercase().contains(query))
}

fn fixture_text(file: &FileItem) -> String {
    let mut lines = Vec::new();
    let title = file
        .name
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(&file.name);
    lines.push(format!("# {title}"));
    if !file.summary.is_empty() {
        lines.push(String::new());
        lines.push(file.summary.clone());
    }
    if !file.columns.is_empty() {
        lines.push(String::new());
        lines.push(file.columns.join(" | "));
        for row in &file.rows {
            lines.push(row.join(" | "));
        }
    }
    for paragraph in &file.body {
        lines.push(String::new());
        lines.push(paragraph.clone());
    }
    if !file.sources.is_empty() {
        lines.push(String::new());
        lines.push(file.sources.clone());
    }
    lines.join("\n") + "\n"
}

pub(crate) fn export_bytes(
    file: &FileItem,
    content: &[u8],
    destination: Option<&str>,
) -> Result<Value, String> {
    let root = match destination.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => PathBuf::from(value),
        None => crate::settings_export::default_root(),
    };
    fs::create_dir_all(&root)
        .map_err(|error| format!("cannot create {}: {error}", root.display()))?;
    let name = safe_export_name(&file.name);
    let path = unique_path(&root, &name);
    fs::write(&path, content)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    let stamp = utc_stamp();
    let sidecar = sidecar(file, &stamp);
    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or(&name);
    let sidecar_name = format!("{file_name}.hutch.json");
    let sidecar_path = root.join(&sidecar_name);
    let text = serde_json::to_string_pretty(&sidecar)
        .map_err(|error| format!("cannot encode export sidecar: {error}"))?;
    fs::write(&sidecar_path, text + "\n")
        .map_err(|error| format!("cannot write {}: {error}", sidecar_path.display()))?;
    Ok(json!({
        "path": path.to_string_lossy(),
        "files": [file_name, sidecar_name],
        "file_id": file.id,
        "exported_at": stamp,
    }))
}

fn sidecar(file: &FileItem, stamp: &str) -> Value {
    json!({
        "file_id": file.id,
        "name": file.name,
        "prompt": file.prompt,
        "sources": file.source_items,
        "sources_text": file.sources,
        "producing_run": file.run_id,
        "chat_id": file.chat_id,
        "exported_at": stamp,
    })
}

pub fn safe_export_name(name: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("file");
    let cleaned: String = base
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric()
                || matches!(character, ' ' | '-' | '_' | '.' | ',' | '&')
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "file".to_string()
    } else {
        trimmed.to_string()
    }
}

fn unique_path(root: &Path, name: &str) -> PathBuf {
    let candidate = root.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("file");
    let extension = path.extension().and_then(|value| value.to_str());
    for index in 2..1000 {
        let file = match extension {
            Some(extension) => format!("{stem}-{index}.{extension}"),
            None => format!("{stem}-{index}"),
        };
        let candidate = root.join(file);
        if !candidate.exists() {
            return candidate;
        }
    }
    root.join(format!("{stem}-export"))
}

pub(crate) fn utc_stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filenames_stay_inside_the_export_folder() {
        assert_eq!(safe_export_name("../../Report.md"), "Report.md");
        assert_eq!(
            safe_export_name("Standing desk comparison.md"),
            "Standing desk comparison.md"
        );
    }
}
