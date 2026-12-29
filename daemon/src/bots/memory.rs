use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::json::Json;
use crate::store::{EventType, RecordDraft, Source, Store, payload};
use crate::supervisor::paths;
use crate::time::{now_rfc3339, unix_millis};

use super::config;

static WRITE_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn about_you_path(app_data: &Path) -> PathBuf {
    app_data.join("memory").join("about-you.md")
}

pub fn bot_memory_path(app_data: &Path, bot_id: &str) -> PathBuf {
    app_data
        .join("memory")
        .join("bots")
        .join(format!("{bot_id}.md"))
}

pub fn relative_bot_file(bot_id: &str) -> String {
    format!("memory/bots/{bot_id}.md")
}

pub fn load(app_data: &Path, bot_id: &str) -> Result<String, String> {
    config::validate_bot_id(bot_id)?;
    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "About You",
        read_optional(&about_you_path(app_data))?,
    );
    push_section(
        &mut sections,
        &format!("Memory: {bot_id}"),
        read_optional(&bot_memory_path(app_data, bot_id))?,
    );
    for other in config::list(app_data)? {
        if other.id == bot_id {
            continue;
        }
        if !other
            .memory
            .shared_with
            .iter()
            .any(|reader| reader == bot_id)
        {
            continue;
        }
        let text = read_optional(&bot_memory_path(app_data, &other.id))?;
        push_section(&mut sections, &format!("Memory: {}", other.id), text);
    }
    Ok(sections.join("\n\n"))
}

fn push_section(sections: &mut Vec<String>, title: &str, text: Option<String>) {
    let Some(text) = text else {
        return;
    };
    let trimmed = text.trim_end_matches(['\n', '\r']);
    if !trimmed.is_empty() {
        sections.push(format!("## {title}\n{trimmed}"));
    }
}

fn read_optional(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

#[derive(Clone, Debug)]
pub struct MemoryWrite {
    pub run_id: String,
    pub bot_id: String,
    pub file: String,
    pub diff: String,
    pub proposed_seq: u64,
    pub executed_seq: u64,
}

impl MemoryWrite {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("run_id", Json::string(&self.run_id)),
            ("bot_id", Json::string(&self.bot_id)),
            ("file", Json::string(&self.file)),
            ("diff", Json::string(&self.diff)),
            ("proposed_seq", Json::from(self.proposed_seq)),
            ("executed_seq", Json::from(self.executed_seq)),
        ])
    }
}

/// Validates a memory file path relative to app-data: only About You and a
/// named bot's own memory file are valid targets.
pub fn validate_relative_file(file: &str) -> Result<(), String> {
    let parts: Vec<&str> = file.split('/').collect();
    match parts.as_slice() {
        ["memory", "about-you.md"] => Ok(()),
        ["memory", "bots", name] if name.ends_with(".md") => {
            let bot = &name[..name.len() - 3];
            config::validate_bot_id(bot)
        }
        _ => Err("memory file must be memory/about-you.md or memory/bots/<bot>.md".to_string()),
    }
}

/// Resolves a validated relative memory path under app-data.
pub fn file_path(app_data: &Path, file: &str) -> Result<PathBuf, String> {
    validate_relative_file(file)?;
    Ok(app_data.join(file))
}

/// Applies a memory write after an approval and records it as S1.9's
/// memory.write tool.proposed and tool.executed transcript events.
pub fn apply_for_run(
    app_data: &Path,
    store: &Store,
    run_id: &str,
    file: &str,
    new_content: &str,
    approval_id: Option<&str>,
) -> Result<MemoryWrite, String> {
    if crate::policy::carve_out::is_private_run_id(run_id) {
        return Err("a private run cannot write memory; nothing was saved".to_string());
    }
    let detail = store
        .run(run_id)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("run {run_id} is not in the transcript store"))?;
    let bot_id = detail.run.bot_id.clone();
    config::validate_bot_id(&bot_id)?;
    let path = file_path(app_data, file)?;
    let before = read_optional(&path)?.unwrap_or_default();
    let diff = diff_lines(&before, new_content);
    paths::write_atomic(&path, new_content)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    let now = now_rfc3339();
    let counter = WRITE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let call_id = format!("memory-write-{}-{counter}", unix_millis());
    let proposed = proposed_draft(
        run_id,
        &detail.run.session_id,
        &now,
        &call_id,
        &bot_id,
        file,
        &diff,
        approval_id,
    );
    let executed = executed_draft(
        run_id,
        &detail.run.session_id,
        &now,
        &call_id,
        file,
        &diff,
        approval_id,
    );
    let proposed_record = store.append(proposed).map_err(|error| error.to_string())?;
    let executed_record = store.append(executed).map_err(|error| error.to_string())?;
    Ok(MemoryWrite {
        run_id: run_id.to_string(),
        bot_id,
        file: file.to_string(),
        diff,
        proposed_seq: record_seq(&proposed_record),
        executed_seq: record_seq(&executed_record),
    })
}

/// Kept for the S1.9 writer contract: writes the run's own bot memory file and
/// records memory.write events. Run-proposed edits reach this only after the
/// S1.16 approval writes through apply_for_run.
pub fn write_for_run(
    app_data: &Path,
    store: &Store,
    run_id: &str,
    new_content: &str,
) -> Result<MemoryWrite, String> {
    let detail = store
        .run(run_id)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("run {run_id} is not in the transcript store"))?;
    let bot_id = detail.run.bot_id.clone();
    config::validate_bot_id(&bot_id)?;
    let file = relative_bot_file(&bot_id);
    apply_for_run(app_data, store, run_id, &file, new_content, None)
}

fn record_seq(record: &Json) -> u64 {
    record.get("store_seq").and_then(Json::as_u64).unwrap_or(0)
}

#[allow(clippy::too_many_arguments)]
fn proposed_draft(
    run_id: &str,
    session_id: &Option<String>,
    now: &str,
    call_id: &str,
    bot_id: &str,
    file: &str,
    diff: &str,
    approval_id: Option<&str>,
) -> RecordDraft {
    let raw_input = Json::object(vec![
        ("bot_id", Json::string(bot_id)),
        ("file", Json::string(file)),
        ("change", Json::string(diff)),
    ]);
    let payload = payload::tool_proposed(&payload::ToolProposed {
        tool_call_id: call_id,
        tool_name: "memory.write",
        raw_input,
        status: "completed",
        approval_id,
        proposed_at: now,
    });
    let mut draft = RecordDraft::new(
        EventType::ToolProposed,
        run_id,
        now,
        Source::hutch("hutch:memory"),
        payload,
    );
    if let Some(session) = session_id {
        draft = draft.with_session(session.clone());
    }
    draft
}

fn executed_draft(
    run_id: &str,
    session_id: &Option<String>,
    now: &str,
    call_id: &str,
    file: &str,
    diff: &str,
    approval_id: Option<&str>,
) -> RecordDraft {
    let receipt = payload::Receipt {
        receipt_id: format!("receipt-{call_id}"),
        kind: "execution".to_string(),
        tool_call_id: call_id.to_string(),
        approval_id: approval_id.map(str::to_string),
        outcome: "executed".to_string(),
        command: None,
        target: Some(file.to_string()),
        output: Some(diff.to_string()),
        output_truncated: false,
        recorded_at: now.to_string(),
        source_form: "embedded".to_string(),
    };
    let payload = payload::tool_executed(&payload::ToolExecuted {
        tool_call_id: call_id.to_string(),
        tool_name: "memory.write".to_string(),
        status: "completed".to_string(),
        started_at: now.to_string(),
        ended_at: now.to_string(),
        output: Some(diff.to_string()),
        output_truncated: false,
        receipt,
    });
    let mut draft = RecordDraft::new(
        EventType::ToolExecuted,
        run_id,
        now,
        Source::hutch("hutch:memory"),
        payload,
    );
    if let Some(session) = session_id {
        draft = draft.with_session(session.clone());
    }
    draft
}

pub fn diff_lines(before: &str, after: &str) -> String {
    if before == after {
        return String::new();
    }
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();
    if old.len() > 500 || new.len() > 500 {
        return full_diff(&old, &new);
    }
    let table = lcs_table(&old, &new);
    render_diff(&old, &new, &table)
}

fn full_diff(old: &[&str], new: &[&str]) -> String {
    let mut lines = Vec::new();
    lines.extend(old.iter().map(|line| format!("- {line}")));
    lines.extend(new.iter().map(|line| format!("+ {line}")));
    lines.join("\n")
}

fn lcs_table(old: &[&str], new: &[&str]) -> Vec<Vec<usize>> {
    let mut table = vec![vec![0usize; new.len() + 1]; old.len() + 1];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            table[i][j] = if old[i] == new[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    table
}

fn render_diff(old: &[&str], new: &[&str], table: &[Vec<usize>]) -> String {
    let mut lines = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < old.len() && j < new.len() {
        if old[i] == new[j] {
            i += 1;
            j += 1;
        } else if table[i + 1][j] >= table[i][j + 1] {
            lines.push(format!("- {}", old[i]));
            i += 1;
        } else {
            lines.push(format!("+ {}", new[j]));
            j += 1;
        }
    }
    for line in &old[i..] {
        lines.push(format!("- {line}"));
    }
    for line in &new[j..] {
        lines.push(format!("+ {line}"));
    }
    lines.join("\n")
}
