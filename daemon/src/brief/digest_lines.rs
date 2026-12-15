use crate::json::Json;

use super::BriefWindow;

pub(crate) struct DigestLines {
    pub lines: Vec<Json>,
    pub priority_lines: Vec<Json>,
}

pub(crate) fn build(records: &[Json], window: &BriefWindow) -> Result<DigestLines, String> {
    let mut out = DigestLines {
        lines: Vec::new(),
        priority_lines: Vec::new(),
    };
    let Some((digest, store_seq)) = latest_digest(records, window)? else {
        return Ok(out);
    };
    let digest_id = digest
        .get("digest_id")
        .and_then(Json::as_str)
        .ok_or_else(|| "digest record has no digest_id".to_string())?;
    for run in digest
        .get("runs")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
    {
        let line = run_line(run, digest_id, store_seq)?;
        out.lines.push(line);
    }
    for failed in digest
        .get("failed_or_interrupted")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
    {
        let run_id = required(failed, "run_id")?;
        let state = failed
            .get("state")
            .and_then(Json::as_str)
            .unwrap_or("unknown");
        let ref_id = format!("digest:{digest_id}:run:{run_id}");
        let source = run_source(failed, run_id, digest_id, store_seq);
        out.priority_lines.push(super::priority_ref(
            &ref_id,
            "overnight_run",
            format!("Priority: overnight run {run_id} ended {state}."),
            source,
        ));
    }
    Ok(out)
}

fn latest_digest(records: &[Json], window: &BriefWindow) -> Result<Option<(Json, u64)>, String> {
    let mut found = None;
    for record in records {
        if record.get("record_kind").and_then(Json::as_str) != Some("unmapped")
            || record.get("source").and_then(Json::as_str) != Some("hutch:digest")
            || record.get("reason").and_then(Json::as_str) != Some("morning digest")
        {
            continue;
        }
        let raw = record
            .get("raw")
            .ok_or_else(|| "digest record has no raw payload".to_string())?;
        let scheduled_for = raw
            .get("scheduled_for")
            .and_then(Json::as_str)
            .ok_or_else(|| "digest record has no scheduled_for".to_string())?;
        if !super::in_window(scheduled_for, window)? {
            continue;
        }
        let store_seq = record.get("store_seq").and_then(Json::as_u64).unwrap_or(0);
        found = Some((raw.clone(), store_seq));
    }
    Ok(found)
}

fn run_line(run: &Json, digest_id: &str, store_seq: u64) -> Result<Json, String> {
    let run_id = required(run, "run_id")?;
    let state = run.get("state").and_then(Json::as_str).unwrap_or("unknown");
    let bot_id = run
        .get("bot_id")
        .and_then(Json::as_str)
        .unwrap_or("unknown");
    let source = run_source(run, run_id, digest_id, store_seq);
    let text = format!("Overnight run {run_id} ({bot_id}) ended {state}.");
    let line_id = format!("digest:{digest_id}:run:{run_id}");
    Ok(super::line(line_id, "overnight_run", text, source))
}

fn run_source(run: &Json, run_id: &str, digest_id: &str, store_seq: u64) -> Json {
    Json::object(vec![
        ("kind", Json::string("run")),
        ("id", Json::string(run_id)),
        ("digest_id", Json::string(digest_id)),
        ("store_seq", Json::from(store_seq)),
        (
            "run_records",
            run.get("records")
                .cloned()
                .unwrap_or(Json::Array(Vec::new())),
        ),
        ("href", Json::string(format!("#/runs/{run_id}"))),
    ])
}

fn required<'a>(value: &'a Json, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| format!("digest entry is missing {key}"))
}
