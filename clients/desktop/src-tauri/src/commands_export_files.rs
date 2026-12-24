use std::path::{Path, PathBuf};

use crate::{files_view, setup};

const MAX_SLUG_BYTES: usize = 48;

pub(crate) fn default_filename(title: &str, format: &str, date: &str) -> String {
    let extension = if format == "json" { "json" } else { "md" };
    let date = date.trim();
    let date = if date.is_empty() { "export" } else { date };
    format!("{}-{date}.{extension}", slug(title))
}

pub(crate) fn slug(text: &str) -> String {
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

pub(crate) fn safe_file_name(name: &str) -> String {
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

pub(crate) fn unique_path(root: &Path, name: &str) -> PathBuf {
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

pub(crate) fn write_under(
    root: &Path,
    default_name: &str,
    content: &str,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(root)
        .map_err(|error| format!("cannot create {}: {error}", root.display()))?;
    let name = safe_file_name(default_name);
    let path = unique_path(root, &name);
    setup::write_atomic(&path, content)?;
    Ok(path)
}

pub(crate) fn write_chosen(path: &Path, format: &str, content: &str) -> Result<PathBuf, String> {
    let mut path = path.to_path_buf();
    if path.extension().is_none() {
        path.set_extension(if format == "json" { "json" } else { "md" });
    }
    setup::write_atomic(&path, content)?;
    Ok(path)
}

pub(crate) fn export_filter(format: &str) -> &'static str {
    if format == "json" {
        "Transcript JSON (*.json)|*.json|All files (*.*)|*.*"
    } else {
        "Markdown (*.md)|*.md|All files (*.*)|*.*"
    }
}

pub(crate) fn utc_date() -> String {
    let stamp = files_view::utc_stamp();
    stamp
        .split('T')
        .next()
        .filter(|value| value.len() == 10)
        .unwrap_or("1970-01-01")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{parse_save_picker, sanitize_default_name};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "hutch-export-command-{name}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp dir");
        path
    }

    #[test]
    fn default_filenames_are_slugs_with_a_date() {
        assert_eq!(
            default_filename("Standing desk comparison!", "markdown", "2026-12-24"),
            "standing-desk-comparison-2026-12-24.md"
        );
        assert_eq!(
            default_filename("  ", "json", "2026-12-24"),
            "session-2026-12-24.json"
        );
        assert_eq!(slug("A".repeat(80).as_str()).len(), 48);
        assert_eq!(slug("../../etc/passwd"), "etc-passwd");
    }

    #[test]
    fn safe_file_names_drop_traversal_and_control_characters() {
        assert_eq!(safe_file_name("../evil.md"), "evil.md");
        assert_eq!(safe_file_name("a\u{0}b.md"), "ab.md");
        assert_eq!(safe_file_name(".."), "export");
        assert_eq!(safe_file_name("notes: today?.md"), "notes today.md");
        assert_eq!(sanitize_default_name("../evil name.md"), "evil-name.md");
        assert_eq!(sanitize_default_name(".."), "export");
    }

    #[test]
    fn write_under_never_overwrites_and_writes_atomically() {
        let root = temp_dir("write");
        let first = write_under(&root, "chat-2026-12-24.md", "one").expect("first");
        let second = write_under(&root, "chat-2026-12-24.md", "two").expect("second");
        assert_eq!(
            first.file_name().and_then(|v| v.to_str()),
            Some("chat-2026-12-24.md")
        );
        assert_eq!(
            second.file_name().and_then(|v| v.to_str()),
            Some("chat-2026-12-24-2.md")
        );
        assert_eq!(std::fs::read_to_string(&first).expect("read"), "one");
        assert_eq!(std::fs::read_to_string(&second).expect("read"), "two");
        let chosen = write_chosen(&root.join("picked"), "json", "{}").expect("chosen");
        assert_eq!(
            chosen.file_name().and_then(|v| v.to_str()),
            Some("picked.json")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn save_picker_output_distinguishes_paths_cancels_and_failures() {
        let picked = parse_save_picker("zenity", Some(0), true, "/tmp/out.md\n", "").expect("ok");
        assert_eq!(picked.as_deref(), Some("/tmp/out.md"));
        let blank = parse_save_picker("zenity", Some(0), true, "", "").expect("ok blank");
        assert_eq!(blank, None);
        let cancelled = parse_save_picker(
            "osascript",
            Some(1),
            false,
            "",
            "execution error: User canceled.",
        )
        .expect("cancel");
        assert_eq!(cancelled, None);
        assert!(parse_save_picker("zenity", Some(1), false, "", "cannot open display").is_err());
        assert!(parse_save_picker("zenity", None, false, "", "").is_err());
    }

    #[test]
    fn export_filters_match_the_format() {
        assert!(export_filter("json").contains("*.json"));
        assert!(export_filter("markdown").contains("*.md"));
        assert_eq!(utc_date().len(), 10);
    }
}
