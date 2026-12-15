use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

pub fn default_root() -> PathBuf {
    if let Some(root) = std::env::var_os("HUTCH_EXPORT_ROOT")
        && !root.is_empty()
    {
        return PathBuf::from(root);
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("Hutch exports")
}

pub fn default_destination() -> PathBuf {
    let base = default_root().join(format!("hutch-export-{}", stamp_compact()));
    unique_destination(base)
}

pub fn export(app_data: &Path, destination: Option<&str>) -> Result<Value, String> {
    let root = resolve_root(destination)?;
    fs::create_dir_all(&root)
        .map_err(|error| format!("cannot create {}: {error}", root.display()))?;
    let mut files: Vec<String> = Vec::new();
    write_readme(&root, app_data, &mut files)?;
    crate::settings_export_transcripts::export_transcripts(app_data, &root, &mut files)?;
    crate::settings_export_files::export_memory(app_data, &root, &mut files)?;
    crate::settings_export_files::export_settings(app_data, &root, &mut files)?;
    let manifest = write_manifest(&root, app_data, &mut files)?;
    files.sort();
    Ok(json!({
        "path": root.to_string_lossy(),
        "files": files,
        "counts": manifest.get("counts").cloned().unwrap_or(Value::Null),
        "exported_at": manifest.get("exported_at").cloned().unwrap_or(Value::Null),
    }))
}

fn resolve_root(destination: Option<&str>) -> Result<PathBuf, String> {
    let Some(value) = destination.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(default_destination());
    };
    let root = PathBuf::from(value);
    if root.exists() {
        return Err(format!(
            "The export folder already exists: {}. Choose a new folder name.",
            root.display()
        ));
    }
    Ok(root)
}

fn unique_destination(base: PathBuf) -> PathBuf {
    if !base.exists() {
        return base;
    }
    for index in 2..1000 {
        let candidate = PathBuf::from(format!("{}-{index}", base.to_string_lossy()));
        if !candidate.exists() {
            return candidate;
        }
    }
    base
}

fn write_readme(root: &Path, app_data: &Path, files: &mut Vec<String>) -> Result<(), String> {
    let text = format!(
        "HUTCH EXPORT\n============\n\nExported: {}\nSource data folder: {}\n\nThis folder is plain text and can be read without Hutch.\n\nContents:\n  transcripts/events.jsonl  raw append-only transcript records (one JSON object per line)\n  transcripts/runs.md       human-readable run summaries and event list\n  memory/about-you.md       the shared About You file, if present\n  memory/bots/<bot>.md      each assistant's own memory file, if present\n  memory/README.txt         the memory split and sharing grants as they stood\n  settings/                 bot, policy, provider, router and desktop settings (plain JSON)\n  manifest.json             file list and counts for this export\n\nProvider keys are NOT included. Keys live only in the OS keychain; provider\nfiles carry only the keychain reference, never the key itself.\n",
        utc_stamp(),
        app_data.display()
    );
    write_file(root, "README.txt", &text, files)
}

fn write_manifest(root: &Path, app_data: &Path, files: &mut Vec<String>) -> Result<Value, String> {
    let record_count = match files
        .iter()
        .find(|name| name.as_str() == "transcripts/events.jsonl")
    {
        Some(_) => count_lines(&root.join("transcripts/events.jsonl"))?,
        None => 0,
    };
    let mut listed = files.clone();
    listed.sort();
    listed.push("manifest.json".to_string());
    let manifest = json!({
        "exported_at": utc_stamp(),
        "source_app_data": app_data.to_string_lossy(),
        "key_material_included": false,
        "counts": {
            "transcript_records": record_count,
            "files": listed.len(),
        },
        "files": listed,
    });
    let text = serde_json::to_string_pretty(&manifest)
        .map_err(|error| format!("cannot encode manifest: {error}"))?;
    write_file(root, "manifest.json", &(text + "\n"), files)?;
    Ok(manifest)
}

fn count_lines(path: &Path) -> Result<usize, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    Ok(text.lines().filter(|line| !line.trim().is_empty()).count())
}

pub(crate) fn write_file(
    root: &Path,
    relative: &str,
    text: &str,
    files: &mut Vec<String>,
) -> Result<(), String> {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    fs::write(&path, text).map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    if !files.iter().any(|item| item == relative) {
        files.push(relative.to_string());
    }
    Ok(())
}

pub(crate) fn read_optional(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

fn utc_stamp() -> String {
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

fn stamp_compact() -> String {
    utc_stamp()
        .chars()
        .filter_map(|character| match character {
            '-' | ':' | 'Z' => None,
            'T' => Some('-'),
            other => Some(other),
        })
        .collect()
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
