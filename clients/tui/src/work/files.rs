use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

const META_SUFFIX: &str = ".meta.json";

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct FileVersion {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub current: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct FileExport {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct FileSource {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub seq: Option<u64>,
    #[serde(default)]
    pub href: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Deliverable {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub size: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub made_by: String,
    #[serde(default)]
    pub made_by_name: String,
    #[serde(default)]
    pub from_chat_id: String,
    #[serde(default)]
    pub from_chat_title: String,
    #[serde(default)]
    pub when: String,
    #[serde(default)]
    pub filter: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub body: Vec<String>,
    #[serde(default)]
    pub columns: Vec<String>,
    #[serde(default)]
    pub rows: Vec<Vec<String>>,
    #[serde(default)]
    pub sources: String,
    #[serde(default)]
    pub versions: Vec<FileVersion>,
    #[serde(default)]
    pub exports: Vec<FileExport>,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub source_items: Vec<FileSource>,
    #[serde(default)]
    pub run_id: String,
    #[serde(default)]
    pub chat_id: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub content_error: Option<String>,
}

impl Deliverable {
    pub fn state_word(&self) -> String {
        if self.status.trim().is_empty() {
            "no status recorded".to_string()
        } else {
            self.status.trim().to_string()
        }
    }

    pub fn state_glyph(&self, unicode: bool) -> char {
        match self.status.trim() {
            "failed" => {
                if unicode {
                    '\u{2715}'
                } else {
                    'x'
                }
            }
            "needs-you" => {
                if unicode {
                    '\u{29d7}'
                } else {
                    '!'
                }
            }
            "shared" => {
                if unicode {
                    '\u{2713}'
                } else {
                    '+'
                }
            }
            _ => {
                if unicode {
                    '\u{25cb}'
                } else {
                    '.'
                }
            }
        }
    }

    pub fn author(&self) -> String {
        if self.made_by_name.trim().is_empty() {
            self.made_by.clone()
        } else {
            self.made_by_name.clone()
        }
    }

    /// HTML deliverables keep their source in a `.html`/`.htm` sidecar and are
    /// shown as read-only source in the terminal; live preview is Desktop-only.
    pub fn is_html(&self) -> bool {
        let lower = self.name.trim().to_ascii_lowercase();
        lower.ends_with(".html") || lower.ends_with(".htm")
    }
}

pub fn drafts_dir(app_data: &Path) -> PathBuf {
    app_data.join("drafts")
}

pub fn load_deliverables(app_data: &Path) -> Result<Vec<Deliverable>, String> {
    let directory = drafts_dir(app_data);
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", directory.display())),
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(META_SUFFIX))
        })
        .collect();
    paths.sort();
    let mut items = Vec::new();
    for path in paths {
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let mut item: Deliverable = serde_json::from_str(&text)
            .map_err(|error| format!("bad draft metadata {}: {error}", path.display()))?;
        if item.id.trim().is_empty() {
            return Err(format!("bad draft metadata {}: missing id", path.display()));
        }
        let (content_path, extension) = content_path(&directory, &item);
        match fs::read_to_string(&content_path) {
            Ok(content) => item.content = content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                item.content_error = Some(format!(
                    "draft {extension} is missing at {}",
                    content_path.display()
                ));
            }
            Err(error) => {
                item.content_error =
                    Some(format!("cannot read {}: {error}", content_path.display()));
            }
        }
        items.push(item);
    }
    Ok(items)
}

fn content_path(directory: &Path, item: &Deliverable) -> (PathBuf, &'static str) {
    let lower = item.name.trim().to_ascii_lowercase();
    if lower.ends_with(".html") {
        return (directory.join(format!("{}.html", item.id)), "html");
    }
    if lower.ends_with(".htm") {
        return (directory.join(format!("{}.htm", item.id)), "htm");
    }
    (directory.join(format!("{}.md", item.id)), "markdown")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_sidecars_with_prompt_sources_and_recorded_status() {
        let base = std::env::temp_dir().join(format!("hutch-tui-files-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        assert_eq!(load_deliverables(&base), Ok(Vec::new()));
        let drafts = drafts_dir(&base);
        fs::create_dir_all(&drafts).expect("drafts");
        let sidecar = serde_json::json!({
            "id": "draft-run-1",
            "name": "Report.md",
            "kind": "Draft",
            "size": "12 B",
            "status": "needs-you",
            "made_by": "research",
            "made_by_name": "Scout",
            "when": "2026-12-15T22:35:05Z",
            "prompt": "Review the overnight inbox",
            "sources": "Sources: 1 record from this run.",
            "source_items": [{
                "kind": "tool",
                "label": "write_file",
                "detail": "notes.txt",
                "seq": 12,
                "href": "#/runs/run-1"
            }],
            "body": ["Report", "Checked the inbox."],
            "run_id": "run-1"
        });
        fs::write(
            drafts.join("draft-run-1.meta.json"),
            serde_json::to_string(&sidecar).expect("json"),
        )
        .expect("meta");
        fs::write(
            drafts.join("draft-run-1.md"),
            "Report\n\nChecked the inbox.\n",
        )
        .expect("markdown");
        let items = load_deliverables(&base).expect("load");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].prompt, "Review the overnight inbox");
        assert_eq!(items[0].state_word(), "needs-you");
        assert_eq!(items[0].source_items.len(), 1);
        assert_eq!(items[0].content, "Report\n\nChecked the inbox.\n");
        assert!(items[0].content_error.is_none());
        fs::remove_file(drafts.join("draft-run-1.md")).expect("remove");
        let items = load_deliverables(&base).expect("load again");
        assert!(items[0].content_error.is_some());
        fs::write(drafts.join("bad.meta.json"), "not json").expect("bad");
        assert!(load_deliverables(&base).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn loads_html_sidecar_source_for_terminal_reading() {
        let base =
            std::env::temp_dir().join(format!("hutch-tui-files-html-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let drafts = drafts_dir(&base);
        fs::create_dir_all(&drafts).expect("drafts");
        let sidecar = serde_json::json!({
            "id": "draft-html-1",
            "name": "page.html",
            "kind": "HTML",
            "status": "shared"
        });
        fs::write(
            drafts.join("draft-html-1.meta.json"),
            serde_json::to_string(&sidecar).expect("json"),
        )
        .expect("meta");
        fs::write(
            drafts.join("draft-html-1.html"),
            "<!doctype html><h1>Local page</h1>\n",
        )
        .expect("html");
        let items = load_deliverables(&base).expect("load");
        assert_eq!(items.len(), 1);
        assert!(items[0].is_html());
        assert!(items[0].content_error.is_none());
        assert!(items[0].content.contains("Local page"));
        let _ = fs::remove_dir_all(&base);
    }
}
