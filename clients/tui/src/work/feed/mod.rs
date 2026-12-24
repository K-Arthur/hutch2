mod instructions;
mod source;

use std::collections::BTreeSet;

use serde_json::Value;

pub use instructions::{FeedEditorDraft, FeedInstructionsView, FeedVersion, STARTERS};
pub use source::{BriefSource, NextLook, next_look, priority_refs, resolve_source_lines};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BriefLine {
    pub line_id: String,
    pub kind: String,
    pub subject_kind: Option<String>,
    pub reference: Option<String>,
    pub text: String,
    pub source: BriefSource,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BriefView {
    pub brief_id: String,
    pub kind: String,
    pub scheduled_for: String,
    pub scheduled_for_local: String,
    pub timezone: String,
    pub prepared_at: String,
    pub window_start: String,
    pub window_end: String,
    pub skipped_occurrences: u64,
    pub no_changes: bool,
    pub summary: String,
    pub priorities: Vec<BriefLine>,
    pub overnight_changes: Vec<BriefLine>,
    pub waiting_approvals: Vec<BriefLine>,
    pub standing_rules: Option<BriefLine>,
    pub records: Vec<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeedCardKind {
    NeedsYou,
    FoundForYou,
    OvernightRun,
}

impl FeedCardKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::NeedsYou => "NEEDS YOU",
            Self::FoundForYou => "NEW FOR YOU",
            Self::OvernightRun => "OVERNIGHT RUN",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedCard {
    pub id: String,
    pub kind: FeedCardKind,
    pub line: BriefLine,
    pub priority: bool,
}

pub fn parse_brief(value: &Value) -> Result<BriefView, String> {
    if !value.is_object() {
        return Err("brief response is not an object".to_string());
    }
    let brief_id = required_text(value, "brief_id")?;
    let records = value
        .get("records")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_default();
    let standing_rules = match value.get("standing_rules") {
        None | Some(Value::Null) => None,
        Some(item) => Some(parse_line(item, "standing_rules")?),
    };
    Ok(BriefView {
        brief_id,
        kind: text(value, "kind"),
        scheduled_for: text(value, "scheduled_for"),
        scheduled_for_local: text(value, "scheduled_for_local"),
        timezone: text(value, "timezone"),
        prepared_at: text(value, "prepared_at"),
        window_start: text(value, "window_start"),
        window_end: text(value, "window_end"),
        skipped_occurrences: value
            .get("skipped_occurrences")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        no_changes: value
            .get("no_changes")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        summary: text(value, "summary"),
        priorities: parse_lines(value.get("priorities"), "priorities")?,
        overnight_changes: parse_lines(value.get("overnight_changes"), "overnight_changes")?,
        waiting_approvals: parse_lines(value.get("waiting_approvals"), "waiting_approvals")?,
        standing_rules,
        records,
    })
}

fn parse_lines(value: Option<&Value>, field: &str) -> Result<Vec<BriefLine>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    if value.is_null() {
        return Ok(Vec::new());
    }
    let items = value
        .as_array()
        .ok_or_else(|| format!("brief {field} must be an array"))?;
    items
        .iter()
        .map(|item| parse_line(item, field))
        .collect::<Result<Vec<_>, _>>()
}

fn parse_line(value: &Value, field: &str) -> Result<BriefLine, String> {
    if !value.is_object() {
        return Err(format!("brief {field} line must be an object"));
    }
    let line_id = required_text(value, "line_id")
        .map_err(|_| format!("brief {field} line has no line_id"))?;
    let source_value = value
        .get("source")
        .filter(|source| source.is_object())
        .ok_or_else(|| format!("brief line {line_id} has no source object"))?;
    Ok(BriefLine {
        line_id,
        kind: text(value, "kind"),
        subject_kind: optional_text(value, "subject_kind"),
        reference: optional_text(value, "ref"),
        text: text(value, "text"),
        source: BriefSource::from_value(source_value),
    })
}

pub fn build_cards(brief: &BriefView, is_private: impl Fn(&str) -> bool) -> Vec<FeedCard> {
    let refs = priority_refs(&brief.priorities);
    let mut needs_you = Vec::new();
    let mut found_for_you = Vec::new();
    let mut overnight_runs = Vec::new();
    let mut seen = BTreeSet::new();
    for line in &brief.waiting_approvals {
        push_line(
            FeedCardKind::NeedsYou,
            line,
            &refs,
            &is_private,
            &mut seen,
            &mut needs_you,
        );
    }
    for line in &brief.overnight_changes {
        let kind = if line.source.watcher_kind() {
            FeedCardKind::FoundForYou
        } else if line.source.kind == "run" {
            FeedCardKind::OvernightRun
        } else if line.source.kind == "approval" {
            FeedCardKind::NeedsYou
        } else {
            continue;
        };
        let target = match kind {
            FeedCardKind::NeedsYou => &mut needs_you,
            FeedCardKind::FoundForYou => &mut found_for_you,
            FeedCardKind::OvernightRun => &mut overnight_runs,
        };
        push_line(kind, line, &refs, &is_private, &mut seen, target);
    }
    for line in &brief.priorities {
        let target_id = line
            .reference
            .clone()
            .unwrap_or_else(|| line.line_id.clone());
        if seen.contains(&target_id) || seen.contains(&line.line_id) {
            continue;
        }
        let kind = classify(line);
        let Some(kind) = kind else {
            continue;
        };
        let target = match kind {
            FeedCardKind::NeedsYou => &mut needs_you,
            FeedCardKind::FoundForYou => &mut found_for_you,
            FeedCardKind::OvernightRun => &mut overnight_runs,
        };
        let mut promoted = line.clone();
        promoted.line_id = target_id;
        push_card(kind, promoted, true, &is_private, &mut seen, target);
    }
    let mut cards = Vec::new();
    cards.extend(needs_you);
    cards.extend(found_for_you);
    cards.extend(overnight_runs);
    cards
}

fn classify(line: &BriefLine) -> Option<FeedCardKind> {
    if line.source.watcher_kind() {
        return Some(FeedCardKind::FoundForYou);
    }
    match line.source.kind.as_str() {
        "approval" => Some(FeedCardKind::NeedsYou),
        "run" => Some(FeedCardKind::OvernightRun),
        _ => None,
    }
}

fn push_line(
    kind: FeedCardKind,
    line: &BriefLine,
    refs: &BTreeSet<String>,
    is_private: &impl Fn(&str) -> bool,
    seen: &mut BTreeSet<String>,
    target: &mut Vec<FeedCard>,
) {
    let priority = refs.contains(&line.line_id);
    push_card(kind, line.clone(), priority, is_private, seen, target);
}

fn push_card(
    kind: FeedCardKind,
    line: BriefLine,
    priority: bool,
    is_private: &impl Fn(&str) -> bool,
    seen: &mut BTreeSet<String>,
    target: &mut Vec<FeedCard>,
) {
    if line_is_private(&line, is_private) || !seen.insert(line.line_id.clone()) {
        return;
    }
    let id = line.line_id.clone();
    target.push(FeedCard {
        id,
        kind,
        line,
        priority,
    });
}

fn line_is_private(line: &BriefLine, is_private: &impl Fn(&str) -> bool) -> bool {
    if let Some(run_id) = line.source.source_run_id()
        && is_private(run_id)
    {
        return true;
    }
    if line.source.kind == "run" && is_private(&line.source.id) {
        return true;
    }
    false
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn optional_text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
}

fn required_text(value: &Value, key: &str) -> Result<String, String> {
    optional_text(value, key).ok_or_else(|| format!("brief has no {key}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn brief_json() -> Value {
        json!({
            "brief_id": "brief:2026-12-16T14:00:00Z",
            "scheduled_for": "2026-12-16T14:00:00Z",
            "scheduled_for_local": "2026-12-16T07:00:00",
            "timezone": "America/Vancouver",
            "prepared_at": "2026-12-16T14:00:05Z",
            "no_changes": false,
            "summary": "Morning brief: 1 priorities, 3 overnight changes, 1 waiting approvals.",
            "priorities": [{
                "line_id": "priority:approval:a-1",
                "kind": "priority",
                "subject_kind": "approval",
                "ref": "approval:a-1",
                "text": "Priority: Waiting approval a-1",
                "source": {"kind": "approval", "id": "a-1", "run_id": "run-1", "store_seq": 10}
            }, {
                "line_id": "priority:digest:digest:2026-12-16T14:00:00Z:run:run-2",
                "kind": "priority",
                "subject_kind": "overnight_run",
                "ref": "digest:digest:2026-12-16T14:00:00Z:run:run-2",
                "text": "Priority: overnight run failed",
                "source": {"kind": "run", "id": "run-2", "digest_id": "digest:2026-12-16T14:00:00Z", "store_seq": 12}
            }],
            "waiting_approvals": [{
                "line_id": "approval:a-1",
                "kind": "approval",
                "text": "Waiting approval a-1",
                "source": {"kind": "approval", "id": "a-1", "run_id": "run-1", "store_seq": 10, "summary": "path: notes.txt"}
            }],
            "overnight_changes": [{
                "line_id": "change:diff-1:added:fresh.txt",
                "kind": "watcher_change",
                "text": "folder watched-docs: added fresh.txt",
                "source": {"kind": "folder", "id": "fresh.txt", "watcher_id": "watched-docs", "path": "/tmp/watched/fresh.txt", "change": "added", "diff_id": "diff-1", "store_seq": 11, "observed_at": "2026-12-16T05:05:00Z"}
            }, {
                "line_id": "digest:digest:2026-12-16T14:00:00Z:run:run-2",
                "kind": "overnight_run",
                "text": "Overnight run run-2 (hutch) ended failed.",
                "source": {"kind": "run", "id": "run-2", "digest_id": "digest:2026-12-16T14:00:00Z", "store_seq": 12, "run_records": [8, 9, 10]}
            }, {
                "line_id": "digest:digest:2026-12-16T14:00:00Z:run:run-private",
                "kind": "overnight_run",
                "text": "Overnight run run-private ended completed.",
                "source": {"kind": "run", "id": "run-private", "digest_id": "digest:2026-12-16T14:00:00Z", "store_seq": 13}
            }],
            "standing_rules": {
                "line_id": "standing-rule-audit:2026-12-16T14:00:00Z",
                "kind": "standing_rule_audit",
                "text": "Standing rules in the last 24 hours: 1 created, 0 used, 0 expired, 0 revoked.",
                "source": {"kind": "standing_rule", "id": "standing-rules:window", "rule_ids": ["rule-1"], "records": [6, 7]}
            }
        })
    }

    #[test]
    fn brief_cards_follow_real_sources_and_exclude_private_runs() {
        let brief = parse_brief(&brief_json()).expect("brief");
        let cards = build_cards(&brief, |run_id| run_id == "run-private");
        assert_eq!(cards.len(), 3);
        assert_eq!(cards[0].kind, FeedCardKind::NeedsYou);
        assert!(cards[0].priority);
        assert_eq!(cards[1].kind, FeedCardKind::FoundForYou);
        assert_eq!(cards[2].kind, FeedCardKind::OvernightRun);
        assert!(cards[2].priority);
        assert!(!cards.iter().any(|card| card.id.contains("private")));
        let lines = source::resolve_source_lines(
            &[json!({
                "store_seq": 11, "record_kind": "unmapped",
                "source": "hutch:watcher", "reason": "watch diff",
                "raw": {"source_id": "watched-docs"}
            })],
            &cards[1].line.source,
        );
        assert!(lines[1].contains("watch diff"));
    }
}
