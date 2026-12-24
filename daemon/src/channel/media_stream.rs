//! SSE streaming for media job progress logs.

use std::io::{self, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use crate::media::RouteError;
use crate::media::events::MediaEvent;

use super::{ChannelState, http, sse};

pub(super) fn job_events(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
    job_id: &str,
) -> Result<(), String> {
    let after = event_cursor(request);
    match state.media.subscribe_job_events(job_id, after) {
        Ok((replay, receiver)) => stream_log(stream, &replay, receiver),
        Err(error) => report(stream, error),
    }
}

pub(super) fn global_events(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let (replay, receiver) = state.media.subscribe_global_events(event_cursor(request));
    stream_log(stream, &replay, receiver)
}

fn event_cursor(request: &http::Request) -> u64 {
    request
        .query_value("after")
        .or_else(|| request.header("last-event-id"))
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(0)
}

fn stream_log(
    stream: &mut TcpStream,
    replay: &[MediaEvent],
    receiver: std::sync::mpsc::Receiver<MediaEvent>,
) -> Result<(), String> {
    if sse::write_headers(stream).is_err() {
        return Ok(());
    }
    for event in replay {
        if write_event(stream, event).is_err() {
            return Ok(());
        }
    }
    loop {
        match receiver.recv_timeout(Duration::from_secs(15)) {
            Ok(event) => {
                if write_event(stream, &event).is_err() {
                    return Ok(());
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if sse::keep_alive(stream).is_err() {
                    return Ok(());
                }
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

fn write_event(stream: &mut TcpStream, event: &MediaEvent) -> io::Result<()> {
    write!(
        stream,
        "id: {}\nevent: {}\ndata: {}\n\n",
        event.seq, event.name, event.payload
    )?;
    stream.flush()
}

fn report(stream: &mut TcpStream, error: RouteError) -> Result<(), String> {
    super::routes::respond_problem(
        stream,
        error.0,
        super::problem::Problem::new(error.1, error.2),
    );
    Ok(())
}
