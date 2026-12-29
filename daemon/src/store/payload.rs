use crate::json::Json;

use super::cost::{CostInput, Total};

mod persistent;
pub use persistent::*;

#[derive(Clone, Debug)]
pub struct RunStarted {
    pub prompt: String,
    pub bot_id: String,
    pub backend: String,
    pub provider: String,
    pub model: String,
    pub routing_chain: Vec<String>,
    pub routing_index: u32,
    pub routing_variant: Option<String>,
    pub request_id: String,
    pub turn: u32,
}

pub fn run_started(input: &RunStarted) -> Json {
    Json::object(vec![
        ("prompt", Json::string(&input.prompt)),
        ("bot_id", Json::string(&input.bot_id)),
        ("backend", Json::string(&input.backend)),
        ("provider", Json::string(&input.provider)),
        ("model", Json::string(&input.model)),
        (
            "routing",
            Json::object(vec![
                (
                    "fallback_chain",
                    Json::Array(input.routing_chain.iter().map(Json::from).collect()),
                ),
                ("fallback_index", Json::from(input.routing_index)),
                ("variant", Json::from(input.routing_variant.clone())),
            ]),
        ),
        ("request_id", Json::string(&input.request_id)),
        ("turn", Json::from(input.turn)),
    ])
}

pub struct ToolProposed<'a> {
    pub tool_call_id: &'a str,
    pub tool_name: &'a str,
    pub raw_input: Json,
    pub status: &'a str,
    pub approval_id: Option<&'a str>,
    pub proposed_at: &'a str,
}

pub fn tool_proposed(input: &ToolProposed<'_>) -> Json {
    Json::object(vec![
        ("tool_call_id", Json::string(input.tool_call_id)),
        ("tool_name", Json::string(input.tool_name)),
        ("raw_input", input.raw_input.clone()),
        ("status", Json::string(input.status)),
        ("approval_id", Json::from(input.approval_id)),
        ("proposed_at", Json::string(input.proposed_at)),
    ])
}

pub fn tool_proposed_with_args(
    mut payload: Json,
    args_source: Option<&str>,
    args_source_seq: Option<u64>,
) -> Json {
    if let (Some(source), Json::Object(entries)) = (args_source, &mut payload) {
        entries.push(("args_source".to_string(), Json::string(source)));
    }
    if let (Some(seq), Json::Object(entries)) = (args_source_seq, &mut payload) {
        entries.push(("args_source_seq".to_string(), Json::from(seq)));
    }
    payload
}

#[derive(Clone, Copy, Debug)]
pub struct Money {
    pub known: bool,
    pub amount_usd: Option<f64>,
    pub basis: &'static str,
}

impl Money {
    pub fn unknown() -> Self {
        Self {
            known: false,
            amount_usd: None,
            basis: "unknown",
        }
    }

    pub fn hutch(amount_usd: f64) -> Self {
        Self {
            known: true,
            amount_usd: Some(amount_usd),
            basis: "hutch_computed",
        }
    }

    pub fn to_json(self) -> Json {
        Json::object(vec![
            ("known", Json::from(self.known)),
            ("amount_usd", Json::from(self.amount_usd)),
            ("basis", Json::string(self.basis)),
        ])
    }
}

pub struct ApprovalRequested<'a> {
    pub approval_id: &'a str,
    pub source_approval_id: &'a str,
    pub correlated_tool_call_id: Option<&'a str>,
    pub action_class: &'a str,
    pub action_tool: &'a str,
    pub target_kind: &'a str,
    pub target_value: &'a str,
    pub kind: Option<&'a str>,
    pub computer: Option<&'a Json>,
    pub command: Option<&'a str>,
    pub summary: &'a str,
    pub summary_truncated: bool,
    pub cost_so_far: Money,
    pub options: Vec<&'a str>,
    pub expires_at: &'a str,
    pub policy_reason: Option<&'a str>,
    pub decision_id: Option<&'a str>,
    pub requested_at: Option<&'a str>,
}

pub fn approval_requested(input: &ApprovalRequested<'_>) -> Json {
    let mut fields = vec![
        ("approval_id", Json::string(input.approval_id)),
        ("source_approval_id", Json::string(input.source_approval_id)),
        (
            "correlated_tool_call_id",
            Json::from(input.correlated_tool_call_id),
        ),
        (
            "action",
            Json::object(vec![
                ("class", Json::string(input.action_class)),
                ("tool", Json::string(input.action_tool)),
            ]),
        ),
        (
            "target",
            Json::object(vec![
                ("kind", Json::string(input.target_kind)),
                ("value", Json::string(input.target_value)),
            ]),
        ),
        ("command", Json::from(input.command)),
        ("summary", Json::string(input.summary)),
        ("summary_truncated", Json::from(input.summary_truncated)),
        ("cost_so_far", input.cost_so_far.to_json()),
        (
            "options",
            Json::Array(
                input
                    .options
                    .iter()
                    .map(|value| Json::string(*value))
                    .collect(),
            ),
        ),
        ("expires_at", Json::string(input.expires_at)),
        ("policy_reason", Json::from(input.policy_reason)),
        ("decision_id", Json::from(input.decision_id)),
        ("requested_at", Json::from(input.requested_at)),
    ];
    if let Some(kind) = input.kind {
        fields.push(("kind", Json::string(kind)));
    }
    if let Some(computer) = input.computer {
        fields.push(("computer", computer.clone()));
    }
    Json::object(fields)
}

pub fn policy_decision(decision: Json, approval_id: Option<&str>) -> Json {
    Json::object(vec![
        ("decision", decision),
        ("approval_id", Json::from(approval_id)),
    ])
}

pub fn approval_terminal_state(approval_id: &str, state: &str, reason: &str) -> Json {
    Json::object(vec![
        ("approval_id", Json::string(approval_id)),
        ("state", Json::string(state)),
        ("reason", Json::string(reason)),
    ])
}

pub struct ApprovalDecided<'a> {
    pub approval_id: &'a str,
    pub decision: &'a str,
    pub option_id: &'a str,
    pub decided_by: &'a str,
    pub decided_at: &'a str,
    pub standing_rule_id: Option<&'a str>,
}

pub fn approval_decided(input: &ApprovalDecided<'_>) -> Json {
    Json::object(vec![
        ("approval_id", Json::string(input.approval_id)),
        ("decision", Json::string(input.decision)),
        ("option_id", Json::string(input.option_id)),
        ("decided_by", Json::string(input.decided_by)),
        ("decided_at", Json::string(input.decided_at)),
        ("standing_rule_id", Json::from(input.standing_rule_id)),
    ])
}

#[derive(Clone, Debug)]
pub struct Receipt {
    pub receipt_id: String,
    pub kind: String,
    pub tool_call_id: String,
    pub approval_id: Option<String>,
    pub outcome: String,
    pub command: Option<String>,
    pub target: Option<String>,
    pub output: Option<String>,
    pub output_truncated: bool,
    pub recorded_at: String,
    pub source_form: String,
}

impl Receipt {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("receipt_id", Json::string(&self.receipt_id)),
            ("kind", Json::string(&self.kind)),
            ("tool_call_id", Json::string(&self.tool_call_id)),
            ("approval_id", Json::from(self.approval_id.clone())),
            ("outcome", Json::string(&self.outcome)),
            ("command", Json::from(self.command.clone())),
            ("target", Json::from(self.target.clone())),
            ("output", Json::from(self.output.clone())),
            ("output_truncated", Json::from(self.output_truncated)),
            ("recorded_at", Json::string(&self.recorded_at)),
            ("source_form", Json::string(&self.source_form)),
        ])
    }
}

pub struct ToolExecuted {
    pub tool_call_id: String,
    pub tool_name: String,
    pub status: String,
    pub started_at: String,
    pub ended_at: String,
    pub output: Option<String>,
    pub output_truncated: bool,
    pub receipt: Receipt,
}

pub fn tool_executed(input: &ToolExecuted) -> Json {
    Json::object(vec![
        ("tool_call_id", Json::string(&input.tool_call_id)),
        ("tool_name", Json::string(&input.tool_name)),
        ("status", Json::string(&input.status)),
        ("started_at", Json::string(&input.started_at)),
        ("ended_at", Json::string(&input.ended_at)),
        (
            "result",
            Json::object(vec![
                ("output", Json::from(input.output.clone())),
                ("truncated", Json::from(input.output_truncated)),
            ]),
        ),
        ("receipt", input.receipt.to_json()),
    ])
}

pub fn receipt_stored(receipt: &Receipt) -> Json {
    Json::object(vec![("receipt", receipt.to_json())])
}

#[derive(Clone, Copy, Debug)]
pub struct CostSummary {
    pub run_total_usd: Option<f64>,
    pub priced_tokens: u64,
    pub unpriced_tokens: u64,
    pub pricing_available: bool,
}

impl CostSummary {
    pub fn from_total(total: &Total) -> Self {
        Self {
            run_total_usd: total.spent_usd(),
            priced_tokens: total.priced_tokens,
            unpriced_tokens: total.unpriced_tokens,
            pricing_available: total.pricing_available(),
        }
    }

    pub fn unknown() -> Self {
        Self {
            run_total_usd: None,
            priced_tokens: 0,
            unpriced_tokens: 0,
            pricing_available: false,
        }
    }

    pub fn to_json(self) -> Json {
        Json::object(vec![
            ("run_total_usd", Json::from(self.run_total_usd)),
            ("priced_tokens", Json::from(self.priced_tokens)),
            ("unpriced_tokens", Json::from(self.unpriced_tokens)),
            ("pricing_available", Json::from(self.pricing_available)),
        ])
    }
}

pub fn budget_tick(
    cost: &CostInput,
    run_total_usd: Option<f64>,
    session_total_usd: Option<f64>,
) -> (Json, Total) {
    let (cost_json, total) = cost.record();
    let payload = Json::object(vec![
        ("cost", cost_json),
        ("run_total_usd", Json::from(run_total_usd)),
        ("session_total_usd", Json::from(session_total_usd)),
    ]);
    (payload, total)
}

/// A private run's only record: the same cost shape, plus the bot so the
/// bot rollup can attribute it without a run.started record.
pub fn budget_tick_with_bot(
    cost_json: Json,
    run_total_usd: Option<f64>,
    session_total_usd: Option<f64>,
    bot_id: &str,
) -> Json {
    Json::object(vec![
        ("cost", cost_json),
        ("run_total_usd", Json::from(run_total_usd)),
        ("session_total_usd", Json::from(session_total_usd)),
        ("bot_id", Json::string(bot_id)),
    ])
}

pub fn run_ended(
    stop_reason: &str,
    content: &str,
    chunk_count: u32,
    content_matches: bool,
    ended_at: &str,
    summary: CostSummary,
) -> Json {
    Json::object(vec![
        ("stop_reason", Json::string(stop_reason)),
        ("content", Json::string(content)),
        ("chunk_count", Json::from(chunk_count)),
        ("content_matches", Json::from(content_matches)),
        ("ended_at", Json::string(ended_at)),
        ("cost_summary", summary.to_json()),
        ("terminal", Json::from(true)),
    ])
}
