use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::channel::DaemonClient;
use crate::fixtures::{FileExport, FileItem, FileSource, FileVersion};
use crate::tasks;
use crate::tasks::records;

const RUN_LIMIT: usize = 100;
const TIMEOUT: Duration = Duration::from_millis(1500);
const META_SUFFIX: &str = ".meta.json";

pub fn drafts_dir(app_data: &Path) -> PathBuf {
    app_data.join("drafts")
}

pub fn sync(client: Option<&DaemonClient>, app_data: &Path) -> Vec<FileItem> {
    let directory = drafts_dir(app_data);
    if let Err(error) = fs::create_dir_all(&directory) {
        eprintln!("hutch desktop: cannot create drafts folder: {error}");
        return Vec::new();
    }
    let mut items = read_sidecars(&directory);
    let Some(client) = client else {
        return items;
    };
    let bots = tasks::bot_map(Some(client));
    let Ok(runs) = client.get(&format!("/v1/runs?limit={RUN_LIMIT}"), TIMEOUT) else {
        return items;
    };
    let Some(list) = runs.as_array() else {
        return items;
    };
    for run in list {
        let id = run.get("id").and_then(Value::as_str).unwrap_or("");
        let state = run.get("state").and_then(Value::as_str).unwrap_or("");
        if id.is_empty() || state != "completed" {
            continue;
        }
        let file_id = draft_id(id);
        if items.iter().any(|item| item.id == file_id) {
            continue;
        }
        let Ok(detail) = client.get(&format!("/v1/runs/{id}/detail"), TIMEOUT) else {
            continue;
        };
        let Some((mut file, content)) = file_from_detail(&detail, &bots, &directory, &items) else {
            continue;
        };
        if let Err(error) = write_draft(&directory, &file, &content) {
            eprintln!("hutch desktop: cannot write draft {file_id}: {error}");
            continue;
        }
        file.id = file_id;
        items.push(file);
    }
    items
}

pub fn get(client: Option<&DaemonClient>, app_data: &Path, file_id: &str) -> Option<FileItem> {
    sync(client, app_data)
        .into_iter()
        .find(|item| item.id == file_id)
}

pub fn draft_markdown_path(app_data: &Path, file_id: &str) -> PathBuf {
    drafts_dir(app_data).join(format!("{file_id}.md"))
}

fn draft_id(run_id: &str) -> String {
    format!("draft-{}", records::sanitize(run_id))
}

fn read_sidecars(directory: &Path) -> Vec<FileItem> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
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
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        match serde_json::from_str::<FileItem>(&text) {
            Ok(item) => items.push(item),
            Err(error) => {
                eprintln!(
                    "hutch desktop: bad draft metadata {}: {error}",
                    path.display()
                )
            }
        }
    }
    items
}

fn write_draft(directory: &Path, file: &FileItem, content: &str) -> Result<(), String> {
    let markdown = directory.join(format!("{}.md", file.id));
    fs::write(&markdown, content.as_bytes())
        .map_err(|error| format!("cannot write {}: {error}", markdown.display()))?;
    let meta = directory.join(format!("{}{META_SUFFIX}", file.id));
    let text = serde_json::to_string_pretty(file)
        .map_err(|error| format!("cannot encode draft metadata: {error}"))?;
    fs::write(&meta, text + "\n")
        .map_err(|error| format!("cannot write {}: {error}", meta.display()))
}

struct DraftParts {
    run_id: String,
    content: String,
    prompt: String,
    title: String,
    bot_id: String,
    bot_name: String,
    when: String,
    chat_id: String,
    chat_title: String,
}

fn draft_parts(detail: &Value, bots: &BTreeMap<String, Value>) -> Option<DraftParts> {
    let run = detail.get("run")?;
    let run_id = run.get("id").and_then(Value::as_str)?.to_string();
    let prompt = records::prompt(detail);
    let title = prompt
        .lines()
        .next()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .unwrap_or("Draft")
        .to_string();
    let bot_id = records::bot_id(detail);
    let bot_name = bots
        .get(&bot_id)
        .and_then(|bot| bot.get("name"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .unwrap_or(&bot_id)
        .to_string();
    let when = draft_when(detail, run);
    let (chat_id, chat_title) =
        tasks::chat_identity(detail, bots).unwrap_or_else(|| (String::new(), title.clone()));
    let content = records::ended_content(detail).unwrap_or_else(|| prompt.clone());
    Some(DraftParts {
        run_id,
        content,
        prompt,
        title,
        bot_id,
        bot_name,
        when,
        chat_id,
        chat_title,
    })
}

fn draft_when(detail: &Value, run: &Value) -> String {
    let ended_at = detail
        .get("events")
        .and_then(Value::as_array)
        .and_then(|events| {
            events
                .iter()
                .find(|event| event.get("type").and_then(Value::as_str) == Some("run.ended"))
        })
        .and_then(|event| event.get("payload"))
        .and_then(|payload| payload.get("ended_at"))
        .and_then(Value::as_str)
        .or_else(|| run.get("ended_at").and_then(Value::as_str))
        .or_else(|| run.get("created_at").and_then(Value::as_str));
    human_when(ended_at)
}

fn draft_file(parts: DraftParts, directory: &Path, existing: &[FileItem]) -> (FileItem, String) {
    let name = unique_name(&parts.title, &parts.run_id, directory, existing);
    let sources = source_items_pending();
    let summary = summary_line(&parts.content, &parts.title);
    let id = draft_id(&parts.run_id);
    let file = FileItem {
        id,
        name,
        kind: "Draft".to_string(),
        size: human_size(parts.content.len() as u64),
        status: String::new(),
        made_by: parts.bot_id,
        made_by_name: parts.bot_name,
        from_chat_id: parts.chat_id.clone(),
        from_chat_title: parts.chat_title,
        when: parts.when.clone(),
        filter: "drafts".to_string(),
        summary,
        body: paragraphs(&parts.content),
        columns: Vec::new(),
        rows: Vec::new(),
        sources: sources.0,
        versions: vec![FileVersion {
            label: format!("Version 1 - {}", parts.when),
            note: "Produced by this run".to_string(),
            current: true,
        }],
        exports: vec![
            FileExport {
                label: "Markdown".to_string(),
                note: "The same file, as it is".to_string(),
            },
            FileExport {
                label: "Prompt and sources".to_string(),
                note: "Attached as a sidecar".to_string(),
            },
        ],
        prompt: parts.prompt,
        source_items: sources.1,
        run_id: parts.run_id.clone(),
        chat_id: parts.chat_id,
    };
    (file, parts.content)
}

fn source_items_pending() -> (String, Vec<FileSource>) {
    (String::new(), Vec::new())
}

fn file_from_detail(
    detail: &Value,
    bots: &BTreeMap<String, Value>,
    directory: &Path,
    existing: &[FileItem],
) -> Option<(FileItem, String)> {
    let parts = draft_parts(detail, bots)?;
    let sources = source_items(detail, &parts.run_id);
    let mut result = draft_file(parts, directory, existing);
    result.0.source_items = sources.clone();
    result.0.sources = format!(
        "Sources: {} record{} from this run.",
        sources.len(),
        if sources.len() == 1 { "" } else { "s" }
    );
    Some(result)
}

fn unique_name(title: &str, run_id: &str, directory: &Path, existing: &[FileItem]) -> String {
    let base = format!("{}.md", clean_filename(title));
    let taken = |name: &str| {
        existing.iter().any(|item| item.name == name)
            || directory.join(name.replace(' ', "-")).exists()
    };
    if !taken(&base) {
        return base;
    }
    let suffix = records::sanitize(run_id);
    let short: String = suffix.chars().take(12).collect();
    format!("{} ({short}).md", clean_filename(title))
}

fn clean_filename(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric()
                || matches!(character, ' ' | '-' | '_' | '.' | ',' | '&')
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    let limited: String = trimmed.chars().take(60).collect();
    if limited.is_empty() {
        "draft".to_string()
    } else {
        limited.to_string()
    }
}

fn paragraphs(content: &str) -> Vec<String> {
    let mut result: Vec<String> = content
        .split("\n\n")
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect();
    if result.is_empty() && !content.trim().is_empty() {
        result.push(content.trim().to_string());
    }
    result
}

fn summary_line(content: &str, fallback: &str) -> String {
    let first = content
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or(fallback);
    records::truncate(first, 180)
}

fn source_items(detail: &Value, run_id: &str) -> Vec<FileSource> {
    let mut sources = Vec::new();
    let Some(events) = detail.get("events").and_then(Value::as_array) else {
        return sources;
    };
    for event in events {
        if event.get("type").and_then(Value::as_str) != Some("tool.executed") {
            continue;
        }
        let payload = event.get("payload").cloned().unwrap_or(Value::Null);
        let receipt = payload.get("receipt").cloned().unwrap_or(Value::Null);
        let label = payload
            .get("tool_name")
            .and_then(Value::as_str)
            .unwrap_or("tool")
            .to_string();
        let mut detail_text = first_text([
            receipt.get("command").and_then(Value::as_str),
            receipt.get("target").and_then(Value::as_str),
            payload
                .get("result")
                .and_then(|result| result.get("output"))
                .and_then(Value::as_str),
        ]);
        if let Some(receipt_id) = receipt
            .get("receipt_id")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
        {
            if !detail_text.is_empty() {
                detail_text = format!("{detail_text} · {receipt_id}");
            } else {
                detail_text = receipt_id.to_string();
            }
        }
        let seq = event
            .get("store_seq")
            .or_else(|| event.get("run_seq"))
            .and_then(Value::as_u64);
        sources.push(FileSource {
            kind: "tool".to_string(),
            label,
            detail: detail_text,
            seq,
            href: format!("#/runs/{run_id}"),
        });
    }
    sources
}

fn first_text(values: [Option<&str>; 3]) -> String {
    for value in values.into_iter().flatten() {
        if !value.trim().is_empty() {
            return records::truncate(value, 160);
        }
    }
    String::new()
}

pub fn human_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn human_when(value: Option<&str>) -> String {
    let Some(raw) = value else {
        return "Just now".to_string();
    };
    let head: String = raw.chars().take(16).collect();
    let parts: Vec<&str> = head.split(['T', '-']).collect();
    if parts.len() < 5 {
        return raw.to_string();
    }
    if parts[0].parse::<u32>().is_err()
        || parts[1].parse::<usize>().is_err()
        || parts[2].parse::<u32>().is_err()
    {
        return raw.to_string();
    }
    let short = super::tasks::schedule::short_date(raw);
    let mut words = short.split_whitespace();
    let (Some(day), Some(month)) = (words.next(), words.next()) else {
        return raw.to_string();
    };
    format!("{day} {month} {}:{}", parts[3], parts[4])
}
