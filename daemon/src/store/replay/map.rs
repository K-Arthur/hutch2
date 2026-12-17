use crate::json::Json;
use crate::store::cost::{CostInput, Reconciliation};
use crate::store::payload::{self, ApprovalDecided, ApprovalRequested, CostSummary};
use crate::store::record::EventType;
use crate::store::{Store, StoreError};
use crate::time::add_seconds;

use super::helpers::{
    append, class_for_tool, data, field, map_decision, map_options, run_id, scalar_string, string,
    target_for, ts, u64,
};
use super::tools;
use super::{Approval, ReplayState};

pub(super) fn apply(
    state: &mut ReplayState,
    store: &Store,
    record: &Json,
) -> Result<(), StoreError> {
    match record.get("type").and_then(Json::as_str) {
        Some("run.started") => run_started(state, store, record),
        Some("budget.tick") => budget_tick(state, store, record),
        Some("approval.requested") => approval_requested(state, store, record),
        Some("approval.decided") => approval_decided(state, store, record),
        Some("tool.proposed") => tools::tool_proposed(state, store, record),
        Some("tool.executed") => tools::tool_executed(state, store, record),
        Some("receipt.stored") => tools::receipt_stored(state, store, record),
        Some("run.ended") => run_ended(state, store, record),
        Some(other) => Err(StoreError::Invalid(format!(
            "S0.4 event has unknown type {other}"
        ))),
        None => Err(StoreError::Invalid("S0.4 event has no type".to_string())),
    }
}

fn run_started(state: &mut ReplayState, store: &Store, record: &Json) -> Result<(), StoreError> {
    let data = data(record)?;
    let input = payload::RunStarted {
        prompt: string(data, "prompt")?.to_string(),
        bot_id: state.context.bot_id.clone(),
        backend: state.context.backend.clone(),
        provider: state.context.provider.clone(),
        model: state.context.model.clone(),
        routing_chain: state.context.routing_chain.clone(),
        routing_index: state.context.routing_index,
        routing_variant: None,
        request_id: scalar_string(data, "request_id")?,
        turn: u64(data, "turn")? as u32,
    };
    append(
        state,
        store,
        EventType::RunStarted,
        record,
        payload::run_started(&input),
    )?;
    state.active_run = Some(run_id(record)?.to_string());
    Ok(())
}

fn budget_tick(state: &mut ReplayState, store: &Store, record: &Json) -> Result<(), StoreError> {
    let data = data(record)?;
    let tokens = field(data, "tokens")?;
    let input_tokens = u64(tokens, "input")?;
    let output_tokens = u64(tokens, "output")?;
    let cached_input_tokens = u64(tokens, "cached_input")?;
    let total_tokens = tokens
        .get("total")
        .and_then(Json::as_u64)
        .unwrap_or(input_tokens + output_tokens);
    let run_id = run_id(record)?;
    let cost = CostInput {
        cost_id: format!(
            "cost-{:03}",
            record.get("order").and_then(Json::as_u64).unwrap_or(0)
        ),
        generation_id: None,
        serving_endpoint: Some(state.context.endpoint_name.clone()),
        model: data
            .get("model")
            .and_then(Json::as_str)
            .unwrap_or(&state.context.model)
            .to_string(),
        provider: data
            .get("provider")
            .and_then(Json::as_str)
            .unwrap_or(&state.context.provider)
            .to_string(),
        input_tokens,
        output_tokens,
        cached_input_tokens,
        cache_write_input_tokens: 0,
        cache_write_rate_per_token: None,
        total_tokens,
        unit_prices: Some(state.context.prices),
        provider_cost_usd: None,
        reconciliation: Reconciliation::Unavailable,
    };
    let (_, tick) = cost.record();
    let run_total = state.run_total(run_id).merged(tick);
    state.run_totals.insert(run_id.to_string(), run_total);
    state.session_total = state.session_total.merged(tick);
    let (payload, _) = payload::budget_tick(
        &cost,
        run_total.spent_usd(),
        state.session_total.spent_usd(),
    );
    append(state, store, EventType::BudgetTick, record, payload)
}

fn approval_requested(
    state: &mut ReplayState,
    store: &Store,
    record: &Json,
) -> Result<(), StoreError> {
    let data = data(record)?;
    let tool = string(data, "tool")?.to_string();
    let summary = string(data, "summary")?.to_string();
    let (target_kind, target_value, command) = target_for(&tool, &summary);
    let approval_id = string(data, "approval_id")?.to_string();
    let occurred_at = ts(record)?;
    let expires_at = add_seconds(occurred_at, state.context.approval_timeout_seconds)
        .unwrap_or_else(|| occurred_at.to_string());
    let options = map_options(data.get("options"));
    let input = ApprovalRequested {
        approval_id: &approval_id,
        source_approval_id: string(data, "approval_tool_call_id")?,
        correlated_tool_call_id: None,
        action_class: class_for_tool(&tool),
        action_tool: &tool,
        target_kind,
        target_value: &target_value,
        command: command.as_deref(),
        summary: &summary,
        summary_truncated: false,
        cost_so_far: state.current_money(run_id(record)?),
        options: options.iter().map(String::as_str).collect(),
        expires_at: &expires_at,
        policy_reason: None,
        decision_id: None,
        requested_at: None,
    };
    append(
        state,
        store,
        EventType::ApprovalRequested,
        record,
        payload::approval_requested(&input),
    )?;
    state.approvals.push(Approval {
        approval_id,
        tool,
        consumed: false,
    });
    Ok(())
}

fn approval_decided(
    state: &mut ReplayState,
    store: &Store,
    record: &Json,
) -> Result<(), StoreError> {
    let data = data(record)?;
    let approval_id = string(data, "approval_id")?.to_string();
    let decision = map_decision(string(data, "decision")?)?;
    let input = ApprovalDecided {
        approval_id: &approval_id,
        decision,
        option_id: string(data, "option_id")?,
        decided_by: "user",
        decided_at: ts(record)?,
        standing_rule_id: None,
    };
    append(
        state,
        store,
        EventType::ApprovalDecided,
        record,
        payload::approval_decided(&input),
    )?;
    Ok(())
}

fn run_ended(state: &mut ReplayState, store: &Store, record: &Json) -> Result<(), StoreError> {
    let data = data(record)?;
    let run_id = run_id(record)?;
    let summary = CostSummary::from_total(&state.run_total(run_id));
    let payload = payload::run_ended(
        string(data, "stop_reason")?,
        data.get("content").and_then(Json::as_str).unwrap_or(""),
        data.get("content_chunks")
            .and_then(Json::as_u64)
            .unwrap_or(0) as u32,
        data.get("content_matches")
            .and_then(Json::as_bool)
            .unwrap_or(true),
        ts(record)?,
        summary,
    );
    append(state, store, EventType::RunEnded, record, payload)?;
    state.active_run = None;
    state.run_ends += 1;
    Ok(())
}
