//! The morning brief: deterministic composition from transcript records only.
//! Every line carries its source item's identity; no line is written that does
//! not trace back to a record and the item that record names.

mod approval;
mod audit;
mod digest_lines;
mod watch;

use std::collections::BTreeSet;

use crate::json::Json;

pub struct BriefWindow {
    pub scheduled_for: String,
    pub scheduled_for_local: String,
    pub timezone: String,
    pub prepared_at: String,
    pub skipped_occurrences: usize,
    pub start_epoch: i64,
    pub end_epoch: i64,
}

struct Composed {
    priorities: Vec<Json>,
    overnight_changes: Vec<Json>,
    waiting_approvals: Vec<Json>,
    standing_rules: Json,
    refs: BTreeSet<u64>,
    no_changes: bool,
    summary: String,
    approval_ids: Vec<Json>,
}

pub fn build(records: &[Json], window: &BriefWindow) -> Result<Json, String> {
    let composed = compose(records, window)?;
    Ok(brief_json(window, composed))
}

fn compose(records: &[Json], window: &BriefWindow) -> Result<Composed, String> {
    let watch_lines = watch::build(records, window)?;
    let digest_lines = digest_lines::build(records, window)?;
    let (waiting_approvals, approval_priorities) = approval::build(records, &window.prepared_at);
    let standing_rules = audit::build(records, window)?;
    let mut priorities = Vec::new();
    priorities.extend(digest_lines.priority_lines);
    priorities.extend(approval_priorities);
    priorities.extend(watch_lines.priority_lines);
    let mut overnight_changes = watch_lines.lines;
    overnight_changes.extend(digest_lines.lines);
    let no_changes =
        priorities.is_empty() && overnight_changes.is_empty() && waiting_approvals.is_empty();
    let summary = summary(
        no_changes,
        priorities.len(),
        overnight_changes.len(),
        waiting_approvals.len(),
    );
    let approval_ids = approval_ids(&waiting_approvals);
    let mut refs = BTreeSet::new();
    for line in priorities
        .iter()
        .chain(overnight_changes.iter())
        .chain(waiting_approvals.iter())
    {
        collect_refs(line, &mut refs);
    }
    collect_refs(&standing_rules, &mut refs);
    Ok(Composed {
        priorities,
        overnight_changes,
        waiting_approvals,
        standing_rules,
        refs,
        no_changes,
        summary,
        approval_ids,
    })
}

fn brief_json(window: &BriefWindow, composed: Composed) -> Json {
    let Composed {
        priorities,
        overnight_changes,
        waiting_approvals,
        standing_rules,
        refs,
        no_changes,
        summary,
        approval_ids,
    } = composed;
    Json::object(vec![
        (
            "brief_id",
            Json::string(format!("brief:{}", window.scheduled_for)),
        ),
        ("kind", Json::string("morning_brief")),
        ("scheduled_for", Json::string(&window.scheduled_for)),
        (
            "scheduled_for_local",
            Json::string(&window.scheduled_for_local),
        ),
        ("timezone", Json::string(&window.timezone)),
        ("prepared_at", Json::string(&window.prepared_at)),
        (
            "window_start",
            Json::string(crate::scheduler::format_utc(window.start_epoch)),
        ),
        (
            "window_end",
            Json::string(crate::scheduler::format_utc(window.end_epoch)),
        ),
        (
            "skipped_occurrences",
            Json::from(window.skipped_occurrences),
        ),
        ("no_changes", Json::from(no_changes)),
        ("summary", Json::string(summary)),
        ("priorities", Json::Array(priorities)),
        ("overnight_changes", Json::Array(overnight_changes)),
        ("waiting_approvals", Json::Array(waiting_approvals)),
        ("standing_rules", standing_rules),
        ("approval_ids", Json::Array(approval_ids)),
        (
            "records",
            Json::Array(refs.into_iter().map(Json::from).collect()),
        ),
    ])
}

fn summary(no_changes: bool, priorities: usize, changes: usize, approvals: usize) -> String {
    if no_changes {
        return "No changes overnight.".to_string();
    }
    format!(
        "Morning brief: {priorities} priorities, {changes} overnight changes, {approvals} waiting approvals."
    )
}

fn approval_ids(lines: &[Json]) -> Vec<Json> {
    lines
        .iter()
        .filter_map(|line| {
            line.get("source")
                .and_then(|source| source.get("id"))
                .cloned()
        })
        .collect()
}

pub(crate) fn line(line_id: String, kind: &str, text: String, source: Json) -> Json {
    Json::object(vec![
        ("line_id", Json::string(line_id)),
        ("kind", Json::string(kind)),
        ("text", Json::string(text)),
        ("source", source),
    ])
}

pub(crate) fn priority_line(underlying: &Json, subject_kind: &str) -> Json {
    let ref_id = underlying
        .get("line_id")
        .and_then(Json::as_str)
        .unwrap_or("line");
    let text = underlying.get("text").and_then(Json::as_str).unwrap_or("");
    let source = underlying.get("source").cloned().unwrap_or(Json::Null);
    priority_ref(ref_id, subject_kind, format!("Priority: {text}"), source)
}

pub(crate) fn priority_ref(ref_id: &str, subject_kind: &str, text: String, source: Json) -> Json {
    Json::object(vec![
        ("line_id", Json::string(format!("priority:{ref_id}"))),
        ("kind", Json::string("priority")),
        ("subject_kind", Json::string(subject_kind)),
        ("ref", Json::string(ref_id)),
        ("text", Json::string(text)),
        ("source", source),
    ])
}

pub(crate) fn in_window(timestamp: &str, window: &BriefWindow) -> Result<bool, String> {
    let epoch = crate::scheduler::parse_utc(timestamp)?;
    Ok(epoch > window.start_epoch && epoch <= window.end_epoch)
}

fn collect_refs(line: &Json, refs: &mut BTreeSet<u64>) {
    let Some(source) = line.get("source") else {
        return;
    };
    if let Some(seq) = source.get("store_seq").and_then(Json::as_u64) {
        refs.insert(seq);
    }
    for seq in source
        .get("records")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(Json::as_u64)
    {
        refs.insert(seq);
    }
}
