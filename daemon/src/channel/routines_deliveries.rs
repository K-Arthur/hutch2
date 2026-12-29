//! `GET /v1/routines/deliveries`: routine notifications and failure alerts
//! projected from scheduler delivery records.

use std::net::TcpStream;
use std::sync::Arc;

use crate::json::Json;

use super::ChannelState;
use super::http::Request;
use super::problem::Problem;
use super::routes::{respond, respond_problem};

pub(super) fn deliveries(
    state: &Arc<ChannelState>,
    request: &Request,
    stream: &mut TcpStream,
) -> Result<(), String> {
    let limit = request.query_u32("limit", 50).unwrap_or(50).clamp(1, 500) as usize;
    let target = request.query_value("target");
    if let Some(target) = target
        && !matches!(target, "conversation" | "feed")
    {
        return fail(
            stream,
            400,
            Problem::new("invalid_query", "target must be conversation or feed"),
        );
    }
    let kind = request.query_value("kind");
    if let Some(kind) = kind
        && !matches!(kind, "notify" | "alert")
    {
        return fail(
            stream,
            400,
            Problem::new("invalid_query", "kind must be notify or alert"),
        );
    }
    let routine_id = request.query_value("routine_id");
    let records = state.store.scheduler_records();
    let items = crate::scheduler::routine_deliveries(&records, target, kind, routine_id, limit);
    send(stream, 200, &Json::Array(items))
}

fn send(stream: &mut TcpStream, status: u16, value: &Json) -> Result<(), String> {
    respond(stream, status, value);
    Ok(())
}

fn fail(stream: &mut TcpStream, status: u16, problem: Problem) -> Result<(), String> {
    respond_problem(stream, status, problem);
    Ok(())
}
