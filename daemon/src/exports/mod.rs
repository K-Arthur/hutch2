//! Read-only session transcript export: deterministic JSON and human-readable
//! Markdown built from the coalesced transcript store, with every string
//! re-scrubbed through the fail-closed secret scrub.

mod document;
mod markdown;
mod model;
mod request;

#[cfg(test)]
mod tests;

use crate::json::Json;
use crate::private::PrivateRuns;
use crate::scrub::SecretScrubber;
use crate::store::{RunDetail, Store, Total};

pub use model::{ExportError, ExportFormat, ExportOutcome, ExportRequest, SessionInfo};
pub use request::{parse_query_request, parse_request};

use document::Counts;

pub const MAX_EXPORT_BYTES: usize = 32 * 1024 * 1024;
pub const LIVE_PRIVATE_WARNING: &str =
    "This private session was exported from live in-memory state; the daemon did not persist it.";

pub fn export(
    store: &Store,
    private: Option<&PrivateRuns>,
    scrubber: &SecretScrubber,
    request: &ExportRequest,
    run_cap_usd: Option<f64>,
    exported_at: &str,
) -> Result<ExportOutcome, ExportError> {
    let scrub = scrubber
        .collect()
        .map_err(|_| ExportError::scrub_unavailable())?;
    let (runs, counts, total, live_private) =
        collect_runs(store, private, request, run_cap_usd, &scrub)?;
    let session = scrub.scrub_json(&request.session.to_json());
    let warnings = if live_private {
        vec![LIVE_PRIVATE_WARNING.to_string()]
    } else {
        Vec::new()
    };
    let content = match request.format {
        ExportFormat::Json => document::build_json(
            &session,
            &runs,
            &counts,
            &total,
            exported_at,
            !live_private,
            &warnings,
        )
        .to_string(),
        ExportFormat::Markdown => markdown::render(
            &session,
            &runs,
            &counts,
            &total,
            exported_at,
            live_private,
            &warnings,
        ),
    };
    let content = scrub.scrub(&content);
    if content.len() > MAX_EXPORT_BYTES {
        return Err(ExportError::too_large());
    }
    let filename = filename(&session, request.format, exported_at);
    Ok(ExportOutcome {
        format: request.format,
        filename,
        content,
        run_ids: request.run_ids.clone(),
        record_count: counts.records(),
        exported_at: exported_at.to_string(),
    })
}

fn collect_runs(
    store: &Store,
    private: Option<&PrivateRuns>,
    request: &ExportRequest,
    run_cap_usd: Option<f64>,
    scrub: &crate::scrub::SecretScrub,
) -> Result<(Vec<Json>, Counts, Total, bool), ExportError> {
    let mut runs = Vec::with_capacity(request.run_ids.len());
    let mut counts = Counts::default();
    let mut total = Total::new();
    let mut live_private = false;
    for run_id in &request.run_ids {
        let (mut detail, is_private) = load_detail(store, private, request, run_id)?;
        live_private |= is_private;
        sort_events(&mut detail.events);
        counts.runs += 1;
        counts.events += detail.events.len();
        counts.unmapped += detail.unmapped.len();
        total = total.merged(detail.run.cost);
        let run_json = export_run_json(&detail, run_cap_usd);
        runs.push(scrub.scrub_json(&run_json));
    }
    Ok((runs, counts, total, live_private))
}

fn load_detail(
    store: &Store,
    private: Option<&PrivateRuns>,
    request: &ExportRequest,
    run_id: &str,
) -> Result<(RunDetail, bool), ExportError> {
    let private_run = private.filter(|runs| runs.is_private(run_id));
    if let Some(runs) = private_run {
        if !request.allow_live_private {
            return Err(ExportError::private_not_exportable(
                "private chats are not saved and cannot be exported",
            ));
        }
        let detail = runs
            .detail(run_id, store)
            .map_err(ExportError::store_error)?
            .ok_or_else(|| {
                ExportError::private_not_exportable("this private chat has no live content")
            })?;
        if detail.run.terminal {
            return Err(ExportError::private_not_exportable(
                "this private chat has ended and its content was discarded; there is nothing saved to export",
            ));
        }
        return Ok((detail, true));
    }
    let detail = store
        .run(run_id)
        .map_err(|error| ExportError::store_error(error.to_string()))?;
    if let Some(detail) = detail {
        return Ok((detail, false));
    }
    let records = store
        .run_records(run_id)
        .map_err(|error| ExportError::store_error(error.to_string()))?;
    if records
        .iter()
        .any(|record| record.get("type").and_then(Json::as_str) == Some("budget.tick"))
    {
        return Err(ExportError::private_not_exportable(
            "private runs keep only cost ticks and no transcript content",
        ));
    }
    Err(ExportError::run_not_found(run_id))
}

fn sort_events(events: &mut [Json]) {
    events.sort_by_key(|event| {
        (
            event.get("run_seq").and_then(Json::as_u32).unwrap_or(0),
            event.get("store_seq").and_then(Json::as_u64).unwrap_or(0),
        )
    });
}

fn export_run_json(detail: &RunDetail, run_cap_usd: Option<f64>) -> Json {
    Json::object(vec![
        ("run", detail.run.to_json()),
        ("events", Json::Array(detail.events.clone())),
        (
            "unmapped",
            Json::Array(detail.unmapped.iter().map(unmapped_entry).collect()),
        ),
        (
            "tool_calls",
            Json::Array(
                detail
                    .tool_calls
                    .iter()
                    .map(|call| call.to_json())
                    .collect(),
            ),
        ),
        (
            "context_accounting",
            crate::store::context_accounting_json(detail.context_accounting.as_ref()),
        ),
        ("run_cap_usd", Json::from(run_cap_usd)),
    ])
}

fn unmapped_entry(record: &Json) -> Json {
    let seq = record
        .get("store_seq")
        .or_else(|| record.get("seq"))
        .cloned()
        .unwrap_or(Json::Null);
    let source = record
        .get("source")
        .filter(|value| matches!(value, Json::String(_)))
        .cloned()
        .unwrap_or_else(|| Json::string(""));
    let reason = record
        .get("reason")
        .filter(|value| matches!(value, Json::String(_)))
        .cloned()
        .unwrap_or_else(|| Json::string(""));
    Json::object(vec![
        ("seq", seq),
        ("source", source),
        ("reason", reason),
        ("raw", record.get("raw").cloned().unwrap_or(Json::Null)),
    ])
}

fn filename(session: &Json, format: ExportFormat, exported_at: &str) -> String {
    let title = session.get("title").and_then(Json::as_str).unwrap_or("");
    let slug = slugify(title);
    let stamp = compact_stamp(exported_at);
    format!("hutch-session-{slug}-{stamp}.{}", format.extension())
}

fn slugify(title: &str) -> String {
    let mut slug = String::new();
    let mut pending_dash = false;
    for character in title.chars() {
        if character.is_ascii_alphanumeric() {
            if pending_dash && !slug.is_empty() {
                slug.push('-');
            }
            pending_dash = false;
            slug.push(character.to_ascii_lowercase());
            if slug.len() >= 48 {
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

fn compact_stamp(exported_at: &str) -> String {
    let digits: String = exported_at.chars().filter(char::is_ascii_digit).collect();
    if digits.len() >= 14 {
        format!("{}-{}", &digits[..8], &digits[8..14])
    } else {
        "export".to_string()
    }
}
