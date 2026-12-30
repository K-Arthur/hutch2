//! Routine notification delivery: post a result or failure alert into the
//! routine's conversation and record it for the Feed. Text is scrubbed
//! fail-closed before it is stored anywhere new.

use std::sync::Arc;

use crate::channel::ChannelState;
use crate::json::Json;
use crate::routines::model::Routine;
use crate::routines::steps_parse::MAX_NOTIFY_TEXT;
use crate::store::Store;

use super::clock::parse_utc;
use super::records;
use super::routine_records;
use super::routine_runner::Attempt;
use super::run_bridge;

pub(super) struct DeliveryOutcome {
    pub delivered: bool,
    pub failed: bool,
}

pub(super) fn clean_text(state: &Arc<ChannelState>, text: &str) -> String {
    let scrubbed = state.scrubber.scrub_text(text.trim());
    let mut out: String = scrubbed.chars().take(MAX_NOTIFY_TEXT).collect();
    if scrubbed.chars().count() > MAX_NOTIFY_TEXT {
        out.push('…');
    }
    out
}

pub(super) fn append_delivery(
    store: &Store,
    records: &mut Vec<Json>,
    entries: Vec<(&'static str, Json)>,
) -> Result<(), String> {
    let stored = records::append(
        store,
        records::SCHEDULER_SESSION,
        records::SCHEDULER_SOURCE,
        records::ROUTINE_DELIVERY,
        Json::object(entries),
    )?;
    records.push(stored);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn deliver(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    routine: &Routine,
    attempt: &Attempt<'_>,
    step_index: u32,
    kind: &str,
    text: &str,
    now: &str,
) -> Result<DeliveryOutcome, String> {
    let text = clean_text(state, text);
    let entries_base: Vec<(&'static str, Json)> = vec![
        ("routine_id", Json::string(&routine.id)),
        ("bot_id", Json::string(&routine.agent)),
        ("firing", Json::string(&attempt.firing)),
        ("firing_id", Json::string(&attempt.firing_id)),
        ("attempt", Json::from(attempt.attempt)),
        ("step_index", Json::from(step_index)),
        ("kind", Json::string(kind)),
        ("delivered_at", Json::string(now)),
    ];
    let mut delivered = false;
    let mut failed = false;
    if routine.delivery.conversation {
        let (status, extra) = deliver_conversation(state, routine, &text);
        let mut entries = entries_base.clone();
        entries.push(("target", Json::string("conversation")));
        entries.push(("status", Json::string(status)));
        entries.extend(extra);
        append_delivery(store, records, entries)?;
        delivered |= status == "delivered";
        failed |= status != "delivered";
    }
    if routine.delivery.feed {
        let mut entries = entries_base.clone();
        entries.push(("target", Json::string("feed")));
        entries.push(("status", Json::string("delivered")));
        entries.push(("title", Json::string(&routine.name)));
        entries.push(("text", Json::string(&text)));
        append_delivery(store, records, entries)?;
        delivered = true;
    }
    Ok(DeliveryOutcome { delivered, failed })
}

pub(super) fn deliver_conversation(
    state: &Arc<ChannelState>,
    routine: &Routine,
    text: &str,
) -> (&'static str, Vec<(&'static str, Json)>) {
    let conversation_id = match run_bridge::routine_conversation(state, &routine.agent) {
        Ok(id) => id,
        Err(_) => {
            return (
                "failed",
                vec![("code", Json::string("conversation_unavailable"))],
            );
        }
    };
    let author = format!("routine:{}", routine.id);
    match state
        .conversations
        .post_notice(&conversation_id, &author, text)
    {
        Ok(message_id) => (
            "delivered",
            vec![
                ("message_id", Json::string(&message_id)),
                ("conversation_id", Json::string(&conversation_id)),
            ],
        ),
        Err(error) => ("failed", vec![("code", Json::string(error.code))]),
    }
}

/// The latest completed `agent_turn` answer before `before_index` in this
/// firing, if any.
pub(super) fn last_answer(
    store: &Store,
    records: &[Json],
    routine_id: &str,
    firing: &str,
    before_index: u32,
) -> Option<String> {
    let mut chosen: Option<(u32, String)> = None;
    for record in routine_records::of_routine(records, routine_id) {
        if record.get("reason").and_then(Json::as_str) != Some(records::ROUTINE_STEP) {
            continue;
        }
        let Some(raw) = records::raw(record) else {
            continue;
        };
        if records::text(raw, "firing") != Some(firing)
            || records::text(raw, "step_kind") != Some("agent_turn")
            || records::text(raw, "status") != Some("done")
        {
            continue;
        }
        let index = routine_records::step_index_of(raw);
        if index >= before_index {
            continue;
        }
        let Some(run_id) = records::text(raw, "run_id") else {
            continue;
        };
        if chosen.as_ref().is_none_or(|(seen, _)| index >= *seen) {
            chosen = Some((index, run_id.to_string()));
        }
    }
    let (_, run_id) = chosen?;
    let detail = store.run(&run_id).ok().flatten()?;
    let ended = detail
        .events
        .iter()
        .rev()
        .find(|event| event.get("type").and_then(Json::as_str) == Some("run.ended"))?;
    let content = ended
        .get("payload")
        .and_then(|payload| payload.get("content"))
        .and_then(Json::as_str)?
        .trim();
    (!content.is_empty()).then(|| content.to_string())
}

/// Evaluates the routine's failure alert after a terminal failed attempt and
/// records/delivers one when the threshold and cooldown allow it.
pub(super) fn maybe_alert(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
) -> Result<(), String> {
    let routine = attempt.routine;
    let now = attempt.now;
    let streak = routine_records::failure_streak(records, &routine.id);
    if streak < routine.failure_alert.after_failures {
        return Ok(());
    }
    let Some(now_epoch) = parse_utc(now).ok() else {
        return Ok(());
    };
    if let Some(last) = routine_records::last_alert_at(records, &routine.id)
        && now_epoch - last < i64::from(routine.failure_alert.cooldown_seconds)
    {
        return Ok(());
    }
    let text = clean_text(
        state,
        &format!(
            "Routine \"{}\" failed {} times in a row.",
            routine.name, streak
        ),
    );
    let raw = Json::object(vec![
        ("routine_id", Json::string(&routine.id)),
        ("bot_id", Json::string(&routine.agent)),
        ("firing", Json::string(&attempt.firing)),
        ("firing_id", Json::string(&attempt.firing_id)),
        ("attempt", Json::from(attempt.attempt)),
        ("failures", Json::from(streak)),
        (
            "after_failures",
            Json::from(routine.failure_alert.after_failures),
        ),
        (
            "cooldown_seconds",
            Json::from(routine.failure_alert.cooldown_seconds),
        ),
        ("alerted_at", Json::string(now)),
        ("text", Json::string(&text)),
    ]);
    let stored = records::append(
        store,
        records::SCHEDULER_SESSION,
        records::SCHEDULER_SOURCE,
        records::ROUTINE_ALERT,
        raw,
    )?;
    records.push(stored);
    deliver_alert(state, store, records, attempt, &text, now)
}

fn deliver_alert(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    attempt: &Attempt<'_>,
    text: &str,
    now: &str,
) -> Result<(), String> {
    let routine = attempt.routine;
    let firing_meta = [
        ("firing", Json::string(&attempt.firing)),
        ("firing_id", Json::string(&attempt.firing_id)),
        ("attempt", Json::from(attempt.attempt)),
    ];
    if routine.delivery.conversation {
        let (status, extra) = deliver_conversation(state, routine, text);
        let mut entries = vec![
            ("routine_id", Json::string(&routine.id)),
            ("bot_id", Json::string(&routine.agent)),
            ("kind", Json::string("alert")),
            ("target", Json::string("conversation")),
            ("status", Json::string(status)),
            ("delivered_at", Json::string(now)),
        ];
        entries.extend(firing_meta.iter().cloned());
        entries.extend(extra);
        append_delivery(store, records, entries)?;
    }
    if routine.delivery.feed {
        let mut entries = vec![
            ("routine_id", Json::string(&routine.id)),
            ("bot_id", Json::string(&routine.agent)),
            ("kind", Json::string("alert")),
            ("target", Json::string("feed")),
            ("status", Json::string("delivered")),
            ("title", Json::string(&routine.name)),
            ("text", Json::string(text)),
            ("delivered_at", Json::string(now)),
        ];
        entries.extend(firing_meta);
        append_delivery(store, records, entries)?;
    }
    Ok(())
}

/// Fetches a condition page once, deterministically, with no model call. A
/// non-2xx answer or a body over 2 MB fails closed; only a SHA-256 is kept.
pub(super) fn fetch_page_digest(url: &str) -> Result<String, String> {
    use crate::provider::{HttpRequest, HttpTransport, SystemHttp};
    const MAX_PAGE_BYTES: usize = 2 * 1024 * 1024;
    let response = SystemHttp.send(&HttpRequest {
        method: "GET".to_string(),
        url: url.to_string(),
        headers: Vec::new(),
        body: None,
    })?;
    if !(200..300).contains(&response.status) {
        return Err(format!("the page answered with status {}", response.status));
    }
    if response.body.len() > MAX_PAGE_BYTES {
        return Err(format!(
            "the page is larger than {} MB",
            MAX_PAGE_BYTES / (1024 * 1024)
        ));
    }
    Ok(crate::sha256::sha256_hex(response.body.as_bytes()))
}
