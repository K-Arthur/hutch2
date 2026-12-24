use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::glyphs::run_word;
use crate::model::{BotView, RunDetail, RunSummary};
use crate::work::chats::{build_chats, chat_snippet, public_chats, truncate};
use crate::work::files::Deliverable;
use crate::work::run::short_id;
use crate::work::search_files::file_hits;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryDoc {
    pub title: String,
    pub source: String,
    pub content: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchKind {
    Chat,
    Bot,
    Run,
    File,
    Memory,
}

impl SearchKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Chat => "CHATS",
            Self::Bot => "BOTS",
            Self::Run => "RUNS",
            Self::File => "FILES",
            Self::Memory => "MEMORY",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchTarget {
    Chat(String),
    Bot(String),
    Run(String),
    /// The deliverable's id, not its position: opening Files reloads the list.
    File(String),
    Memory(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub kind: SearchKind,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub target: SearchTarget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchGroup {
    pub kind: SearchKind,
    pub hits: Vec<SearchHit>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchResult {
    pub query: String,
    pub groups: Vec<SearchGroup>,
    pub total: usize,
}

impl SearchResult {
    pub fn flat(&self) -> Vec<&SearchHit> {
        self.groups
            .iter()
            .flat_map(|group| group.hits.iter())
            .collect()
    }
}

pub fn load_memory(app_data: &Path, bots: &[BotView]) -> Result<Vec<MemoryDoc>, String> {
    let mut docs = Vec::new();
    let about = app_data.join("memory").join("about-you.md");
    push_doc(&mut docs, "About you", "memory/about-you.md", &about)?;
    let directory = app_data.join("memory").join("bots");
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(docs),
        Err(error) => return Err(format!("cannot read {}: {error}", directory.display())),
    };
    let mut paths: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("md"))
        .collect();
    paths.sort();
    for path in paths {
        let stem = path
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        let name = bots
            .iter()
            .find(|bot| bot.id == stem)
            .map(|bot| bot.name.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| stem.to_string());
        let title = format!("{name} memory");
        let source = format!("memory/bots/{stem}.md");
        push_doc(&mut docs, &title, &source, &path)?;
    }
    Ok(docs)
}

fn push_doc(
    docs: &mut Vec<MemoryDoc>,
    title: &str,
    source: &str,
    path: &Path,
) -> Result<(), String> {
    match fs::read_to_string(path) {
        Ok(content) => docs.push(MemoryDoc {
            title: title.to_string(),
            source: source.to_string(),
            content,
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    }
    Ok(())
}

pub fn search_all(
    query: &str,
    runs: &[RunSummary],
    details: &BTreeMap<String, RunDetail>,
    bots: &[BotView],
    main_bot_id: &str,
    files: &[Deliverable],
    memory: &[MemoryDoc],
) -> SearchResult {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return empty_result(query);
    }
    let chats = build_chats(runs, details, bots, main_bot_id);
    let public = public_chats(&chats);
    let mut public_run_ids = BTreeSet::new();
    for chat in &public {
        public_run_ids.extend(chat.run_ids.iter().cloned());
    }
    let mut chat_hits = chat_hits(&needle, &public, bots, details);
    let mut bot_hits = bot_hits(&needle, bots);
    let mut run_hits = run_hits(&needle, runs, details, &public_run_ids, bots);
    let mut file_hits = file_hits(&needle, files);
    let mut memory_hits = memory_hits(&needle, memory);
    sort_hits(&mut chat_hits, &needle);
    sort_hits(&mut bot_hits, &needle);
    sort_hits(&mut run_hits, &needle);
    sort_hits(&mut file_hits, &needle);
    sort_hits(&mut memory_hits, &needle);
    let total =
        chat_hits.len() + bot_hits.len() + run_hits.len() + file_hits.len() + memory_hits.len();
    SearchResult {
        query: query.to_string(),
        groups: vec![
            SearchGroup {
                kind: SearchKind::Chat,
                hits: chat_hits,
            },
            SearchGroup {
                kind: SearchKind::Bot,
                hits: bot_hits,
            },
            SearchGroup {
                kind: SearchKind::Run,
                hits: run_hits,
            },
            SearchGroup {
                kind: SearchKind::File,
                hits: file_hits,
            },
            SearchGroup {
                kind: SearchKind::Memory,
                hits: memory_hits,
            },
        ],
        total,
    }
}

fn empty_result(query: &str) -> SearchResult {
    SearchResult {
        query: query.to_string(),
        groups: [
            SearchKind::Chat,
            SearchKind::Bot,
            SearchKind::Run,
            SearchKind::File,
            SearchKind::Memory,
        ]
        .into_iter()
        .map(|kind| SearchGroup {
            kind,
            hits: Vec::new(),
        })
        .collect(),
        total: 0,
    }
}

fn chat_hits(
    needle: &str,
    chats: &[crate::work::chats::Chat],
    bots: &[BotView],
    details: &BTreeMap<String, RunDetail>,
) -> Vec<SearchHit> {
    chats
        .iter()
        .filter_map(|chat| {
            let bot_name = bot_name(&chat.bot_id, bots);
            let snippet = chat_snippet(chat, details);
            let haystack = format!(
                "{} {} {} {}",
                bot_name,
                chat.title,
                snippet,
                origin_label(&chat.origin)
            )
            .to_lowercase();
            if !haystack.contains(needle) {
                return None;
            }
            let subtitle = if snippet.is_empty() {
                origin_label(&chat.origin)
            } else {
                format!("\"{snippet}\"")
            };
            Some(SearchHit {
                kind: SearchKind::Chat,
                id: chat.id.clone(),
                title: format!("{} · {}", bot_name, chat.title),
                subtitle,
                target: SearchTarget::Chat(chat.id.clone()),
            })
        })
        .collect()
}

fn bot_hits(needle: &str, bots: &[BotView]) -> Vec<SearchHit> {
    bots.iter()
        .filter_map(|bot| {
            let haystack = format!(
                "{} {} {} {}",
                bot.name,
                bot.job_description,
                bot.face,
                bot.workspace.clone().unwrap_or_default()
            )
            .to_lowercase();
            if !haystack.contains(needle) {
                return None;
            }
            let subtitle = if bot.job_description.trim().is_empty() {
                format!("bot {}", bot.id)
            } else {
                bot.job_description.clone()
            };
            Some(SearchHit {
                kind: SearchKind::Bot,
                id: bot.id.clone(),
                title: bot.name.clone(),
                subtitle,
                target: SearchTarget::Bot(bot.id.clone()),
            })
        })
        .collect()
}

fn run_hits(
    needle: &str,
    runs: &[RunSummary],
    details: &BTreeMap<String, RunDetail>,
    public_run_ids: &BTreeSet<String>,
    bots: &[BotView],
) -> Vec<SearchHit> {
    runs.iter()
        .filter_map(|run| {
            if !public_run_ids.contains(&run.id) {
                return None;
            }
            details.get(&run.id)?;
            let bot_name = bot_name(&run.bot_id, bots);
            let haystack = format!(
                "{} {} {} {}",
                run.id,
                run.prompt,
                bot_name,
                run_word(&run.state)
            )
            .to_lowercase();
            if !haystack.contains(needle) {
                return None;
            }
            Some(SearchHit {
                kind: SearchKind::Run,
                id: run.id.clone(),
                title: format!("run {} · {}", short_id(&run.id), truncate(&run.prompt, 48)),
                subtitle: format!("{} · {} · {}", bot_name, run_word(&run.state), run.id),
                target: SearchTarget::Run(run.id.clone()),
            })
        })
        .collect()
}

fn memory_hits(needle: &str, memory: &[MemoryDoc]) -> Vec<SearchHit> {
    memory
        .iter()
        .enumerate()
        .filter_map(|(index, doc)| {
            let haystack = format!("{} {}", doc.title, doc.content).to_lowercase();
            if !haystack.contains(needle) {
                return None;
            }
            let snippet = doc
                .content
                .lines()
                .find(|line| line.to_lowercase().contains(needle))
                .unwrap_or("")
                .trim();
            Some(SearchHit {
                kind: SearchKind::Memory,
                id: doc.source.clone(),
                title: doc.title.clone(),
                subtitle: if snippet.is_empty() {
                    doc.source.clone()
                } else {
                    format!("\"{}\"", truncate(snippet, 64))
                },
                target: SearchTarget::Memory(index),
            })
        })
        .collect()
}

fn sort_hits(hits: &mut [SearchHit], needle: &str) {
    hits.sort_by(|left, right| {
        rank(&left.title, needle)
            .cmp(&rank(&right.title, needle))
            .then_with(|| left.title.to_lowercase().cmp(&right.title.to_lowercase()))
    });
}

fn rank(title: &str, needle: &str) -> u8 {
    let title = title.to_lowercase();
    if title == needle {
        0
    } else if title.contains(needle) {
        1
    } else {
        2
    }
}

fn bot_name(bot_id: &str, bots: &[BotView]) -> String {
    bots.iter()
        .find(|bot| bot.id == bot_id)
        .map(|bot| bot.name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| bot_id.to_string())
}

pub fn origin_label(origin: &str) -> String {
    if let Some(channel) = origin.strip_prefix("channel:") {
        if channel.is_empty() {
            return "via channel".to_string();
        }
        let mut chars = channel.chars();
        let label = match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        };
        return format!("via {label}");
    }
    match origin {
        "main" => "Main chat".to_string(),
        "handoff" => "Handed off from the main chat".to_string(),
        "schedule" => "Scheduled task".to_string(),
        "trigger" => "Triggered task".to_string(),
        "private" => crate::work::chats::PRIVATE_LABEL.to_string(),
        other => other.to_string(),
    }
}
