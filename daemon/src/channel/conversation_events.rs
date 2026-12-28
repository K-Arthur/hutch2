//! `GET /v1/conversations/{id}/events?after=<conv_seq>`: the records of one
//! conversation as server-sent events, catching up from the store and then
//! following live appends. Turn details stay on `/v1/runs/{id}/events`.

use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use crate::conversations::events;
use crate::json::Json;

use super::conversations::{bad_query, problem_ok};
use super::http::Request;
use super::{ChannelState, sse};

const KEEP_ALIVE: Duration = Duration::from_secs(15);

pub(super) fn stream(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
    id: &str,
) -> Result<(), String> {
    if let Err(error) = state.conversations.get(id) {
        return problem_ok(stream, error);
    }
    let after = match request.query_u32("after", 0) {
        Ok(after) => u64::from(after),
        Err(message) => return bad_query(stream, message),
    };
    let (subscriber, receiver) = state.conversations.hub().subscribe(id);
    let result = pump(state, stream, id, after, &receiver);
    state.conversations.hub().unsubscribe(subscriber);
    result
}

fn pump(
    state: &Arc<ChannelState>,
    stream: &mut TcpStream,
    id: &str,
    after: u64,
    receiver: &std::sync::mpsc::Receiver<Json>,
) -> Result<(), String> {
    sse::write_headers(stream).map_err(|error| error.to_string())?;
    let mut last = after;
    let catch_up = state
        .store
        .conversation_events(id, after, usize::MAX)
        .unwrap_or_default();
    let live = std::iter::from_fn(|| next(state, receiver));
    for record in catch_up.into_iter().map(Some).chain(live) {
        let Some(record) = record else {
            if sse::keep_alive(stream).is_err() {
                return Ok(());
            }
            continue;
        };
        let seq = events::conv_seq(&record);
        if seq <= last {
            continue;
        }
        let store_seq = record.get("store_seq").and_then(Json::as_u64).unwrap_or(0);
        if sse::record(stream, store_seq, &record).is_err() {
            return Ok(());
        }
        last = seq;
    }
    Ok(())
}

/// The next live record, `Some(None)` for a keep-alive, `None` to stop.
fn next(
    state: &Arc<ChannelState>,
    receiver: &std::sync::mpsc::Receiver<Json>,
) -> Option<Option<Json>> {
    if state.stop.load(Ordering::SeqCst) {
        return None;
    }
    match receiver.recv_timeout(KEEP_ALIVE) {
        Ok(record) => Some(Some(record)),
        Err(RecvTimeoutError::Timeout) => Some(None),
        Err(RecvTimeoutError::Disconnected) => None,
    }
}
