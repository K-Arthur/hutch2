use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use crate::json::Json;
use crate::store::RunDetail;

use super::super::hub::HubEvent;
use super::super::problem::Problem;
use super::super::{ChannelState, http, sse};
use super::{respond, respond_problem, store};

const KEEP_ALIVE: Duration = Duration::from_secs(15);

pub(super) fn respond_run(
    state: &Arc<ChannelState>,
    stream: &mut TcpStream,
    run_id: &str,
    status: u16,
) -> Result<(), String> {
    match detail(state, run_id)? {
        Some(detail) => respond(stream, status, &detail.run.to_json()),
        None => respond_problem(stream, 404, Problem::new("run_not_found", "run not found")),
    }
    Ok(())
}

pub(super) fn runs_detail(
    state: &Arc<ChannelState>,
    run_id: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    match detail(state, run_id)? {
        Some(detail) => respond(stream, 200, &detail_json(&detail)),
        None => respond_problem(stream, 404, Problem::new("run_not_found", "run not found")),
    }
    Ok(())
}

fn detail_json(detail: &RunDetail) -> Json {
    Json::object(vec![
        ("run", detail.run.to_json()),
        ("events", Json::Array(detail.events.clone())),
        ("unmapped", Json::Array(detail.unmapped.clone())),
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
        ("next_cursor", Json::from(detail.next_cursor)),
        ("run_cap_usd", Json::from(detail.run_cap_usd)),
        (
            "context_accounting",
            crate::store::context_accounting_json(detail.context_accounting.as_ref()),
        ),
    ])
}

pub(super) fn runs_transcript(
    state: &Arc<ChannelState>,
    request: &http::Request,
    run_id: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let after = match request.query_u32("after", 0) {
        Ok(after) => u64::from(after),
        Err(message) => {
            respond_problem(stream, 400, Problem::new("bad_query", message));
            return Ok(());
        }
    };
    let Some(detail) = detail(state, run_id)? else {
        respond_problem(stream, 404, Problem::new("run_not_found", "run not found"));
        return Ok(());
    };
    if state.private.is_private(run_id) {
        let value = Json::object(vec![
            ("run_id", Json::string(run_id)),
            ("events", Json::Array(Vec::new())),
            ("unmapped", Json::Array(Vec::new())),
            ("next_cursor", Json::from(0)),
        ]);
        respond(stream, 200, &value);
        return Ok(());
    }
    let (events, unmapped, cursor) = transcript(&detail, after);
    let value = Json::object(vec![
        ("run_id", Json::string(run_id)),
        ("events", Json::Array(events)),
        ("unmapped", Json::Array(unmapped)),
        ("next_cursor", Json::from(cursor)),
    ]);
    respond(stream, 200, &value);
    Ok(())
}

pub(super) fn runs_events(
    state: &Arc<ChannelState>,
    request: &http::Request,
    run_id: &str,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let after = match request.query_u32("after", 0) {
        Ok(after) => after,
        Err(message) => {
            respond_problem(stream, 400, Problem::new("bad_query", message));
            return Ok(());
        }
    };
    if detail(state, run_id)?.is_none() {
        respond_problem(stream, 404, Problem::new("run_not_found", "run not found"));
        return Ok(());
    }
    if state.private.is_private(run_id) {
        return private_events(state, stream, run_id, after);
    }
    if let Err(error) = sse::write_headers(stream) {
        return Err(error.to_string());
    }
    if sse::state(stream, &state.hub.state(run_id)).is_err() {
        return Ok(());
    }
    let (subscriber, receiver) = state.hub.subscribe(run_id, after);
    let catch_up = state.hub.catch_up(run_id, after).unwrap_or_else(|error| {
        eprintln!("hutch channel: cannot catch up run {run_id}: {error}");
        Vec::new()
    });
    let mut last = after;
    if send_catch_up(stream, catch_up, &mut last).is_err() {
        state.hub.unsubscribe(subscriber);
        return Ok(());
    }
    pump(state, stream, receiver, &mut last);
    state.hub.unsubscribe(subscriber);
    Ok(())
}

fn send_catch_up(
    stream: &mut TcpStream,
    records: Vec<Json>,
    last: &mut u32,
) -> std::io::Result<()> {
    for record in records {
        let seq = run_seq(&record);
        if seq <= *last {
            continue;
        }
        sse::record(stream, store_seq(&record), &record)?;
        *last = seq;
    }
    Ok(())
}

fn pump(
    state: &Arc<ChannelState>,
    stream: &mut TcpStream,
    receiver: std::sync::mpsc::Receiver<HubEvent>,
    last: &mut u32,
) {
    while !state.stop.load(Ordering::SeqCst) {
        match receiver.recv_timeout(KEEP_ALIVE) {
            Ok(HubEvent::Record { store_seq, value }) => {
                let seq = run_seq(&value);
                if seq <= *last {
                    continue;
                }
                if sse::record(stream, store_seq, &value).is_err() {
                    break;
                }
                *last = seq;
            }
            Ok(HubEvent::State(value)) => {
                if sse::state(stream, &value).is_err() {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if sse::keep_alive(stream).is_err() {
                    break;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

pub(super) fn detail(state: &Arc<ChannelState>, run_id: &str) -> Result<Option<RunDetail>, String> {
    let store = store(state)?;
    let detail = match store.run(run_id).map_err(|error| error.to_string())? {
        Some(detail) => Some(detail),
        None => state.private.detail(run_id, &store)?,
    };
    Ok(detail.map(|mut detail| {
        detail.run_cap_usd = current_run_cap(state);
        detail
    }))
}

fn current_run_cap(state: &Arc<ChannelState>) -> Option<f64> {
    state.policy.files().config.caps.per_run_usd
}

fn private_events(
    state: &Arc<ChannelState>,
    stream: &mut TcpStream,
    run_id: &str,
    after: u32,
) -> Result<(), String> {
    if let Err(error) = sse::write_headers(stream) {
        return Err(error.to_string());
    }
    let mut last = u64::from(after);
    let mut sent_state = false;
    let mut idle = Instant::now();
    loop {
        let generation = state.private.approval_generation();
        let snapshot = state.private.state_json(run_id);
        if !sent_state {
            let _ = sse::state(stream, &snapshot);
            sent_state = true;
        }
        for (seq, value) in state.private.events_since(run_id, last) {
            if sse::record(stream, seq, &value).is_err() {
                return Ok(());
            }
            last = seq;
        }
        let terminal = snapshot
            .get("terminal")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        if terminal {
            let _ = sse::state(stream, &snapshot);
            break;
        }
        if state.stop.load(Ordering::SeqCst) {
            break;
        }
        let elapsed = idle.elapsed();
        if elapsed >= KEEP_ALIVE {
            if sse::keep_alive(stream).is_err() {
                break;
            }
            idle = Instant::now();
            continue;
        }
        state
            .private
            .wait_for_approval_change(generation, KEEP_ALIVE - elapsed);
    }
    Ok(())
}

fn transcript(detail: &RunDetail, after: u64) -> (Vec<Json>, Vec<Json>, u64) {
    let mut cursor = 0u64;
    let events: Vec<Json> = detail
        .events
        .iter()
        .filter(|event| store_seq(event) > after)
        .cloned()
        .inspect(|event| cursor = cursor.max(store_seq(event)))
        .collect();
    let unmapped: Vec<Json> = detail
        .unmapped
        .iter()
        .filter(|event| store_seq(event) > after)
        .map(unmapped_entry)
        .collect();
    (events, unmapped, cursor)
}

fn store_seq(record: &Json) -> u64 {
    record.get("store_seq").and_then(Json::as_u64).unwrap_or(0)
}

fn run_seq(record: &Json) -> u32 {
    record.get("run_seq").and_then(Json::as_u32).unwrap_or(0)
}

fn unmapped_entry(record: &Json) -> Json {
    Json::object(vec![
        (
            "seq",
            record.get("store_seq").cloned().unwrap_or(Json::Null),
        ),
        (
            "source",
            record.get("source").cloned().unwrap_or(Json::Null),
        ),
        (
            "reason",
            record.get("reason").cloned().unwrap_or(Json::Null),
        ),
        ("raw", record.get("raw").cloned().unwrap_or(Json::Null)),
    ])
}
