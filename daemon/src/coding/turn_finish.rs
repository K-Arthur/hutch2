//! Run finalisation, snapshots and error records for prompt turns.

use std::time::Instant;

use crate::json::Json;
use crate::store::payload::CostSummary;
use crate::store::{EventType, RecordDraft, Source};
use crate::time::now_rfc3339;

use super::events::TurnEvents;
use super::git;
use super::lock;
use super::turn::{Outcome, TurnStart};

const MAX_SUMMARY_CHARS: usize = 200_000;

pub(crate) fn finish(start: &TurnStart, events: &mut TurnEvents, outcome: Outcome) {
    events.maybe_flush(true);
    events.finish_proposals();
    let content = truncate(&events.content());
    let (stop_reason, source_ref, detail) = match outcome {
        Outcome::Prompt {
            stop_reason,
            detail,
        } => (stop_reason, "coding".to_string(), detail),
        Outcome::Aborted {
            stop_reason,
            source_ref,
            detail,
        } => (stop_reason.to_string(), source_ref.to_string(), detail),
    };
    if !detail.is_empty() {
        record_detail(start, &detail);
    }
    record_snapshot(start);
    let ended_at = now_rfc3339();
    let payload = crate::store::payload::run_ended(
        &stop_reason,
        &content,
        events.chunk_count,
        true,
        &ended_at,
        CostSummary::unknown(),
    );
    let draft = RecordDraft::new(
        EventType::RunEnded,
        &start.run_id,
        &ended_at,
        Source::hutch(source_ref.clone()),
        payload,
    )
    .with_session(&start.live.session_id);
    if let Err(error) = start.service.store.append(draft) {
        eprintln!("hutch coding: cannot store run end: {error}");
    }
    let _ = start
        .service
        .policy
        .withdraw_run(&start.run_id, "run ended before a decision");
    start.service.attribution.finish(&start.run_id);
    release_turn(start, source_ref == "supervisor:interrupted");
}

fn release_turn(start: &TurnStart, interrupted: bool) {
    start.process.unsubscribe(&start.engine_session_id);
    let mut active = lock(&start.live.active);
    if active
        .as_ref()
        .is_some_and(|turn| turn.run_id == start.run_id)
    {
        *active = None;
    }
    drop(active);
    lock(&start.service.inner).active_runs.remove(&start.run_id);
    if let Ok(mut used) = start.live.last_used.lock() {
        *used = Instant::now();
    }
    if interrupted && !start.process.is_alive() {
        lock(&start.service.inner)
            .live_sessions
            .remove(&start.live.session_id);
    }
}

fn record_detail(start: &TurnStart, detail: &str) {
    let raw = Json::object(vec![
        ("event", Json::string("coding_turn_error")),
        ("detail", Json::string(truncate(detail))),
    ]);
    let _ = start.service.store.append_unmapped(
        &start.run_id,
        "hutch:coding",
        "coding turn error",
        raw,
    );
}

fn record_snapshot(start: &TurnStart) {
    let summary = git::inspect(&start.workspace);
    if !summary.is_repo {
        return;
    }
    let hashes = git::file_hashes(&start.workspace, &summary.files);
    let files = hashes
        .iter()
        .map(|(path, digest)| {
            Json::object(vec![
                ("path", Json::string(path)),
                ("sha256", Json::string(digest)),
            ])
        })
        .collect();
    let raw = Json::object(vec![
        ("artifact_kind", Json::string("coding_turn_snapshot")),
        ("files", Json::Array(files)),
    ]);
    let _ = start.service.store.append_unmapped(
        &start.run_id,
        "hutch:coding",
        "coding turn snapshot",
        raw,
    );
}

fn truncate(text: &str) -> String {
    if text.chars().count() <= MAX_SUMMARY_CHARS {
        return text.to_string();
    }
    text.chars().take(MAX_SUMMARY_CHARS).collect::<String>() + "\n… truncated …"
}
