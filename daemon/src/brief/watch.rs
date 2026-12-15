use crate::json::Json;

use super::BriefWindow;

pub(crate) struct WatchLines {
    pub lines: Vec<Json>,
    pub priority_lines: Vec<Json>,
}

pub(crate) fn build(records: &[Json], window: &BriefWindow) -> Result<WatchLines, String> {
    let mut out = WatchLines {
        lines: Vec::new(),
        priority_lines: Vec::new(),
    };
    for record in records {
        if record.get("record_kind").and_then(Json::as_str) != Some("unmapped")
            || record.get("source").and_then(Json::as_str) != Some("hutch:watcher")
            || record.get("reason").and_then(Json::as_str) != Some("watch diff")
        {
            continue;
        }
        let raw = record
            .get("raw")
            .ok_or_else(|| "watch diff record has no raw payload".to_string())?;
        let observed_at = raw
            .get("observed_at")
            .and_then(Json::as_str)
            .ok_or_else(|| "watch diff record has no observed_at".to_string())?;
        if !super::in_window(observed_at, window)? {
            continue;
        }
        add_diff_lines(record, raw, observed_at, &mut out)?;
    }
    Ok(out)
}

fn add_diff_lines(
    record: &Json,
    raw: &Json,
    observed_at: &str,
    out: &mut WatchLines,
) -> Result<(), String> {
    let store_seq = record.get("store_seq").and_then(Json::as_u64).unwrap_or(0);
    let source_id = required(raw, "source_id")?;
    let watcher_kind = required(raw, "watcher_kind")?;
    let diff_id = raw
        .get("diff_id")
        .and_then(Json::as_str)
        .unwrap_or("watch-diff");
    let wake_required = raw
        .get("wake_required")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    let changes = raw
        .get("changes")
        .and_then(Json::as_array)
        .ok_or_else(|| "watch diff record has no changes array".to_string())?;
    for change in changes {
        let line = change_line(
            change,
            source_id,
            watcher_kind,
            diff_id,
            observed_at,
            store_seq,
        )?;
        if wake_required {
            out.priority_lines
                .push(super::priority_line(&line, "watcher_change"));
        }
        out.lines.push(line);
    }
    Ok(())
}

fn change_line(
    change: &Json,
    source_id: &str,
    watcher_kind: &str,
    diff_id: &str,
    observed_at: &str,
    store_seq: u64,
) -> Result<Json, String> {
    let change_kind = required(change, "change")?;
    let item_id = required(change, "item_id")?;
    let path = required(change, "path")?;
    let source = Json::object(vec![
        ("kind", Json::string(watcher_kind)),
        ("id", Json::string(item_id)),
        ("watcher_id", Json::string(source_id)),
        ("path", Json::string(path)),
        ("change", Json::string(change_kind)),
        (
            "fingerprint_before",
            change
                .get("fingerprint_before")
                .cloned()
                .unwrap_or(Json::Null),
        ),
        (
            "fingerprint_after",
            change
                .get("fingerprint_after")
                .cloned()
                .unwrap_or(Json::Null),
        ),
        ("diff_id", Json::string(diff_id)),
        ("store_seq", Json::from(store_seq)),
        ("observed_at", Json::string(observed_at)),
    ]);
    let text = format!("{watcher_kind} {source_id}: {change_kind} {item_id}");
    let line_id = format!("change:{diff_id}:{change_kind}:{item_id}");
    Ok(super::line(line_id, "watcher_change", text, source))
}

fn required<'a>(value: &'a Json, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| format!("watch change is missing {key}"))
}
