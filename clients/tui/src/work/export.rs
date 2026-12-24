use std::path::{Path, PathBuf};

use serde_json::Value;

pub const EXPORT_DIR_ENV: &str = "HUTCH_TUI_EXPORT_DIR";
const MAX_SLUG_BYTES: usize = 48;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportedFile {
    pub path: String,
    pub format: String,
    pub bytes: usize,
    pub record_count: usize,
}

pub struct ExportSessionRequest<'a> {
    pub chat_id: &'a str,
    pub title: &'a str,
    pub kind: &'a str,
    pub run_ids: &'a [String],
    pub format: &'a str,
    pub allow_live_private: bool,
}

pub fn parse_export_command(input: &str) -> Result<(String, Option<String>), String> {
    let parts: Vec<&str> = input.split_whitespace().collect();
    if parts.first().copied() != Some("/export") {
        return Err("usage: /export md|json [path]".to_string());
    }
    let format = match parts.get(1).copied() {
        Some("md") | Some("markdown") => "markdown",
        Some("json") => "json",
        _ => return Err("usage: /export md|json [path]".to_string()),
    };
    let destination = (parts.len() > 2).then(|| parts[2..].join(" "));
    Ok((format.to_string(), destination))
}

pub fn save_response(
    app_data: &Path,
    env_dir: Option<&str>,
    destination: Option<&str>,
    format: &str,
    title: &str,
    response: &Value,
) -> Result<ExportedFile, String> {
    let content = response
        .get("content")
        .and_then(Value::as_str)
        .ok_or_else(|| "the daemon sent an export without content".to_string())?;
    let daemon_filename = response.get("filename").and_then(Value::as_str);
    let record_count = response
        .get("record_count")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let default_name = default_filename(title, format, &crate::api::today_utc(), daemon_filename);
    let path = resolve_path(app_data, env_dir, destination, &default_name)?;
    write_atomic(&path, content)?;
    Ok(ExportedFile {
        path: path.display().to_string(),
        format: format.to_string(),
        bytes: content.len(),
        record_count,
    })
}

pub fn resolve_path(
    app_data: &Path,
    env_dir: Option<&str>,
    destination: Option<&str>,
    default_name: &str,
) -> Result<PathBuf, String> {
    if let Some(target) = destination.map(str::trim).filter(|value| !value.is_empty()) {
        let target_path = PathBuf::from(target);
        let directory_target = target.ends_with('/')
            || target.ends_with('\\')
            || target_path.is_dir()
            || target_path.extension().is_none();
        if directory_target {
            std::fs::create_dir_all(&target_path)
                .map_err(|error| format!("cannot create {}: {error}", target_path.display()))?;
            return Ok(unique_path(&target_path, &safe_file_name(default_name)));
        }
        let parent = target_path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        let name = target_path
            .file_name()
            .and_then(|name| name.to_str())
            .map(safe_file_name)
            .unwrap_or_else(|| safe_file_name(default_name));
        return Ok(unique_path(parent, &name));
    }
    let root = export_root(app_data, env_dir)?;
    std::fs::create_dir_all(&root)
        .map_err(|error| format!("cannot create {}: {error}", root.display()))?;
    Ok(unique_path(&root, &safe_file_name(default_name)))
}

pub fn export_root(app_data: &Path, env_dir: Option<&str>) -> Result<PathBuf, String> {
    if let Some(directory) = env_dir.map(str::trim).filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(directory));
    }
    if !app_data.as_os_str().is_empty() {
        return Ok(app_data.join("exports"));
    }
    Err("the app-data folder is unavailable; pass a path or set HUTCH_TUI_EXPORT_DIR".to_string())
}

pub fn default_filename(
    title: &str,
    format: &str,
    date: &str,
    daemon_filename: Option<&str>,
) -> String {
    if let Some(name) = daemon_filename
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        return safe_file_name(name);
    }
    let extension = if format == "json" { "json" } else { "md" };
    let date = date.trim();
    let date = if date.is_empty() { "export" } else { date };
    format!("{}-{date}.{extension}", slug(title))
}

pub fn slug(text: &str) -> String {
    let mut slug = String::new();
    let mut pending_dash = false;
    for character in text.chars() {
        if character.is_ascii_alphanumeric() {
            if pending_dash && !slug.is_empty() {
                slug.push('-');
            }
            pending_dash = false;
            slug.push(character.to_ascii_lowercase());
            if slug.len() >= MAX_SLUG_BYTES {
                break;
            }
        } else {
            pending_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "session".to_string()
    } else {
        slug
    }
}

pub fn safe_file_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = base
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric()
                || matches!(character, ' ' | '-' | '_' | '.' | ',' | '&')
        })
        .collect();
    let trimmed = cleaned.trim_matches(['.', ' ']).to_string();
    if trimmed.is_empty() || trimmed == ".." {
        "export".to_string()
    } else {
        trimmed
    }
}

pub fn unique_path(root: &Path, name: &str) -> PathBuf {
    let candidate = root.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or(name);
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    for index in 2..=1000 {
        let file = if extension.is_empty() {
            format!("{stem}-{index}")
        } else {
            format!("{stem}-{index}.{extension}")
        };
        let candidate = root.join(file);
        if !candidate.exists() {
            return candidate;
        }
    }
    root.join(format!("{stem}-export"))
}

fn write_atomic(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|path| !path.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&temp, content)
        .map_err(|error| format!("cannot write {}: {error}", temp.display()))?;
    if let Err(error) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("cannot finish {}: {error}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "hutch-tui-export-{name}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp dir");
        path
    }

    #[test]
    fn parses_export_commands_with_optional_paths() {
        assert_eq!(
            parse_export_command("/export md").expect("md"),
            ("markdown".to_string(), None)
        );
        assert_eq!(
            parse_export_command("/export json /tmp/desk notes.json").expect("json"),
            ("json".to_string(), Some("/tmp/desk notes.json".to_string()))
        );
        assert!(parse_export_command("/export pdf").is_err());
        assert!(parse_export_command("/export").is_err());
        assert!(parse_export_command("/model").is_err());
    }

    #[test]
    fn filenames_are_slugged_and_traversal_is_stripped() {
        assert_eq!(
            default_filename("Standing desk comparison!", "markdown", "2026-12-24", None),
            "standing-desk-comparison-2026-12-24.md"
        );
        assert_eq!(
            default_filename("", "json", "2026-12-24", Some("daemon-name.json")),
            "daemon-name.json"
        );
        assert_eq!(safe_file_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_file_name(".."), "export");
        assert_eq!(slug("A".repeat(80).as_str()).len(), 48);
    }

    #[test]
    fn save_response_writes_into_the_exports_folder_and_stays_unique() {
        let root = temp_dir("save");
        let app_data = root.join("app-data");
        let response = json!({
            "content": "# Desk\n",
            "filename": "hutch-session-desk-20261224-010203.md",
            "record_count": 4,
        });
        let first =
            save_response(&app_data, None, None, "markdown", "Desk", &response).expect("first");
        let second =
            save_response(&app_data, None, None, "markdown", "Desk", &response).expect("second");
        assert_eq!(first.record_count, 4);
        assert_eq!(first.bytes, "# Desk\n".len());
        assert!(
            first
                .path
                .starts_with(&app_data.join("exports").display().to_string())
        );
        assert!(
            first
                .path
                .ends_with("hutch-session-desk-20261224-010203.md")
        );
        assert!(
            second
                .path
                .ends_with("hutch-session-desk-20261224-010203-2.md")
        );
        assert_eq!(
            std::fs::read_to_string(&first.path).expect("read"),
            "# Desk\n"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn env_dir_and_explicit_destinations_are_honoured() {
        let root = temp_dir("dest");
        let response = json!({ "content": "body", "filename": "out.json", "record_count": 1 });
        let env_dir = root.join("env-exports");
        let via_env = save_response(
            Path::new(""),
            Some(&env_dir.display().to_string()),
            None,
            "json",
            "Desk",
            &response,
        )
        .expect("env");
        assert!(via_env.path.starts_with(&env_dir.display().to_string()));
        let explicit = root.join("named.json");
        let via_path = save_response(
            Path::new(""),
            None,
            Some(&explicit.display().to_string()),
            "json",
            "Desk",
            &response,
        )
        .expect("explicit");
        assert_eq!(via_path.path, explicit.display().to_string());
        let again = save_response(
            Path::new(""),
            None,
            Some(&explicit.display().to_string()),
            "json",
            "Desk",
            &response,
        )
        .expect("unique");
        assert!(again.path.ends_with("named-2.json"));
        let via_dir = root.join("folder");
        let in_dir = save_response(
            Path::new(""),
            None,
            Some(&format!("{}/", via_dir.display())),
            "markdown",
            "Desk",
            &response,
        )
        .expect("dir");
        assert!(in_dir.path.starts_with(&via_dir.display().to_string()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_app_data_without_destination_is_an_honest_error() {
        let response = json!({ "content": "body", "record_count": 1 });
        let error = save_response(Path::new(""), None, None, "markdown", "Desk", &response)
            .expect_err("no root");
        assert!(error.contains("HUTCH_TUI_EXPORT_DIR"), "{error}");
        let empty = save_response(
            Path::new(""),
            None,
            Some("/tmp"),
            "markdown",
            "Desk",
            &json!({ "record_count": 0 }),
        )
        .expect_err("no content");
        assert!(empty.contains("without content"), "{empty}");
    }
}
