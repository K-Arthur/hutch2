//! Run-scoped coding checks records for the lint/test gate and self-review.

use std::sync::Arc;

use crate::json::Json;

use super::checks::{self, CommandResult};
use super::gate::MAX_FIX_ATTEMPTS;
use super::session::StartPayload;
use super::{CodingError, LaneContext, record};

pub(super) fn record_configured(
    context: &Arc<LaneContext>,
    payload: &StartPayload,
    results: &[CommandResult],
    history: &[Json],
    review_json: &Json,
    passed: bool,
) -> Result<(), CodingError> {
    let raw = Json::object(vec![
        ("artifact_kind", Json::string("coding_checks")),
        ("configured", Json::from(true)),
        ("passed", Json::from(passed)),
        ("statement", Json::Null),
        ("max_fix_attempts", Json::from(MAX_FIX_ATTEMPTS)),
        ("fix_attempts", Json::Array(history.to_vec())),
        ("checks", checks::results_json(results)),
        ("self_review", review_json.clone()),
        ("recorded_at", Json::string(crate::time::now_rfc3339())),
    ]);
    record_gate(context, payload, &raw)
}

pub(super) fn record_gate(
    context: &Arc<LaneContext>,
    payload: &StartPayload,
    raw: &Json,
) -> Result<(), CodingError> {
    record::append_checks(&context.store, &payload.run_id, raw).map(|_| ())
}

pub(super) fn plain_record() -> Json {
    Json::object(vec![
        ("artifact_kind", Json::string("coding_checks")),
        ("configured", Json::from(false)),
        ("passed", Json::from(true)),
        (
            "statement",
            Json::string("no lint or test commands configured for this workspace"),
        ),
        ("max_fix_attempts", Json::from(MAX_FIX_ATTEMPTS)),
        ("fix_attempts", Json::Array(Vec::new())),
        ("checks", Json::Array(Vec::new())),
        (
            "self_review",
            Json::object(vec![
                ("agent_prompted", Json::from(false)),
                (
                    "skipped_reason",
                    Json::string("no lint or test commands configured"),
                ),
            ]),
        ),
        ("recorded_at", Json::string(crate::time::now_rfc3339())),
    ])
}

pub(super) fn config_error_record(error: &str) -> Json {
    Json::object(vec![
        ("artifact_kind", Json::string("coding_checks")),
        ("configured", Json::from(true)),
        ("passed", Json::from(false)),
        ("statement", Json::Null),
        ("error", Json::string(error)),
        ("recorded_at", Json::string(crate::time::now_rfc3339())),
    ])
}
