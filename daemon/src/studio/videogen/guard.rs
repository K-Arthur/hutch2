//! 480p fast-draft gate, `hard_no` check, and C3 SpendBook spend-cap guard.
//! Every check runs before any network submission.

use std::path::Path;

use hutch_policy::{ActionClass, Money, PolicyConfig};

use crate::json::Json;
use crate::policy::spend::SpendBook;
use crate::store::cost::NonTokenCostInput;
use crate::store::{RecordDraft, Store};

use super::types::{
    MAX_DRAFT_DURATION_S, VideoGenError, VideoGenErrorKind, VideoGenEstimate, VideoGenRequest,
    VideoGenStage,
};

/// Enforce the 480p / <= 5s fast-draft gate before hitting the network.
pub fn enforce_draft_gate(req: &VideoGenRequest, confirmed: bool) -> Result<(), VideoGenError> {
    if req.stage == VideoGenStage::Draft {
        if req.resolution.is_high_res() && !confirmed {
            return Err(VideoGenError::new(
                VideoGenErrorKind::ConfirmationRequired,
                "confirmation_required",
                format!(
                    "requested {} requires explicit confirmation after a 480p draft preview",
                    req.resolution.as_str()
                ),
            ));
        }
        if req.duration_s > MAX_DRAFT_DURATION_S && !confirmed {
            return Err(VideoGenError::new(
                VideoGenErrorKind::ConfirmationRequired,
                "confirmation_required",
                format!(
                    "draft clips are capped at {MAX_DRAFT_DURATION_S}s; confirm to generate {}s",
                    req.duration_s
                ),
            ));
        }
        return Ok(());
    }
    if !confirmed {
        return Err(VideoGenError::new(
            VideoGenErrorKind::ConfirmationRequired,
            "confirmation_required",
            "promoting to 720p/1080p final generation requires explicit user confirmation",
        ));
    }
    Ok(())
}

/// Reject `contains_ai_face == true` when the active confirmed style profile
/// has a blocking `no_ai_generated_faces` hard-no rule.
pub fn enforce_hard_no(
    app_data: &Path,
    workspace: &Path,
    req: &VideoGenRequest,
) -> Result<(), VideoGenError> {
    if !req.contains_ai_face {
        return Ok(());
    }
    let Some(profile) = crate::media::style::load_effective_profile(app_data, workspace, None)
    else {
        return Ok(());
    };
    let confirmed = profile
        .get("confirmed_at")
        .is_some_and(|v| !matches!(v, Json::Null));
    if !confirmed {
        return Ok(());
    }
    let blocked = profile
        .get("hard_no")
        .and_then(Json::as_array)
        .is_some_and(|rules| {
            rules.iter().any(|entry| {
                entry.get("rule").and_then(Json::as_str) == Some("no_ai_generated_faces")
                    && entry
                        .get("severity")
                        .and_then(Json::as_str)
                        .unwrap_or("block")
                        == "block"
            })
        });
    if blocked {
        return Err(VideoGenError::new(
            VideoGenErrorKind::HardNoBlocked,
            "hard_no_violation",
            "blocked by hard_no rule 'no_ai_generated_faces'",
        ));
    }
    Ok(())
}

/// Evaluate configured run/day/pay spend caps from the C3 transcript store.
/// Refuses paid submissions before touching the network whenever caps are
/// exceeded or spend figures are unknown.
pub fn check_spend_caps(
    store: &Store,
    config: &PolicyConfig,
    run_id: &str,
    now_rfc3339: &str,
    estimate: &VideoGenEstimate,
) -> Result<(), VideoGenError> {
    if estimate.usd <= 0.0 {
        return Ok(());
    }
    if !config.available {
        return Err(VideoGenError::new(
            VideoGenErrorKind::SpendCapExceeded,
            "spend_cap_unavailable",
            "policy config is unavailable; refusing paid video generation",
        ));
    }
    if !config.caps.any_for(ActionClass::Pay) {
        return Ok(());
    }
    let records = store.records().map_err(|err| {
        VideoGenError::new(
            VideoGenErrorKind::SpendCapExceeded,
            "spend_store_unavailable",
            format!("cannot read transcript spend store: {err}"),
        )
    })?;
    let day = now_rfc3339.get(0..10).unwrap_or(now_rfc3339);
    let book = SpendBook::build(&records, run_id, day);
    let amount = Money::hutch(estimate.usd).pico().ok_or_else(|| {
        VideoGenError::new(
            VideoGenErrorKind::SpendCapExceeded,
            "cost_unknown",
            "estimated video generation cost is invalid",
        )
    })?;
    let checks = [
        ("per_run_usd", config.caps.per_run_usd, Some(book.run)),
        ("per_day_usd", config.caps.per_day_usd, Some(book.day)),
        (
            "per_action_class_usd",
            config.caps.for_class(ActionClass::Pay),
            book.by_class.get(&ActionClass::Pay).copied(),
        ),
    ];
    for (name, cap, spend) in checks {
        check_one_cap(name, cap, spend, amount)?;
    }
    Ok(())
}

fn check_one_cap(
    name: &str,
    cap_usd: Option<f64>,
    spend: Option<Money>,
    amount_pico: i64,
) -> Result<(), VideoGenError> {
    let Some(cap) = cap_usd else {
        return Ok(());
    };
    let spent_pico = spend.and_then(|money| money.pico()).ok_or_else(|| {
        VideoGenError::new(
            VideoGenErrorKind::SpendCapExceeded,
            "spend_cap_unknown",
            format!("{name} cannot be evaluated: existing spend figure is unknown"),
        )
    })?;
    let cap_pico = (cap * 1_000_000_000_000.0).round() as i64;
    let projected = spent_pico.saturating_add(amount_pico);
    if projected > cap_pico {
        return Err(VideoGenError::new(
            VideoGenErrorKind::SpendCapExceeded,
            "spend_cap_exceeded",
            format!(
                "{name} cap {cap:.4} USD would be exceeded by projected {:.4} USD",
                hutch_policy::pico_to_usd(projected)
            ),
        ));
    }
    Ok(())
}

/// Record an accepted paid video generation estimate into C3 transcript store
/// using a `pay`-classified `approval.requested` anchor and `budget.tick`.
pub fn record_videogen_spend(
    store: &Store,
    run_id: &str,
    job_id: &str,
    estimate: &VideoGenEstimate,
    now_rfc3339: &str,
) -> Result<(), VideoGenError> {
    if estimate.usd <= 0.0 {
        return Ok(());
    }
    let approval_draft = build_approval_draft(run_id, job_id, estimate, now_rfc3339);
    store.append(approval_draft).map_err(spend_record_err)?;
    let tick_draft = build_tick_draft(run_id, job_id, estimate, now_rfc3339);
    store.append(tick_draft).map_err(spend_record_err)?;
    Ok(())
}

fn spend_record_err(err: crate::store::StoreError) -> VideoGenError {
    VideoGenError::new(
        VideoGenErrorKind::Transient,
        "spend_record_failed",
        format!("cannot record videogen spend: {err}"),
    )
}

fn build_approval_draft(
    run_id: &str,
    job_id: &str,
    estimate: &VideoGenEstimate,
    now_rfc3339: &str,
) -> RecordDraft {
    let payload = Json::object(vec![
        ("approval_id", Json::string(format!("apr_{job_id}"))),
        ("source_approval_id", Json::string(format!("vg_{job_id}"))),
        ("correlated_tool_call_id", Json::Null),
        (
            "action",
            Json::object(vec![
                ("class", Json::string("pay")),
                ("tool", Json::string("studio_videogen")),
            ]),
        ),
        (
            "target",
            Json::object(vec![
                ("kind", Json::string("provider")),
                ("value", Json::string(&estimate.provider)),
            ]),
        ),
        ("command", Json::Null),
        (
            "summary",
            Json::string(format!(
                "Generate {}s {} video via {}",
                estimate.duration_s,
                estimate.resolution.as_str(),
                estimate.model
            )),
        ),
        ("summary_truncated", Json::from(false)),
        (
            "cost_so_far",
            Json::object(vec![
                ("known", Json::from(true)),
                ("amount_usd", Json::from(estimate.usd)),
                ("basis", Json::string("hutch_computed")),
            ]),
        ),
        ("options", Json::Array(vec![Json::string("approve_once")])),
        ("expires_at", Json::string(now_rfc3339)),
    ]);
    RecordDraft::new(
        crate::store::EventType::ApprovalRequested,
        run_id,
        now_rfc3339,
        crate::store::Source::hutch("hutch:studio"),
        payload,
    )
    .with_session("studio")
}

fn build_tick_draft(
    run_id: &str,
    job_id: &str,
    estimate: &VideoGenEstimate,
    now_rfc3339: &str,
) -> RecordDraft {
    let cost_id = format!("cost_{job_id}");
    let cost_input = NonTokenCostInput {
        cost_id: &cost_id,
        model: &estimate.model,
        provider: &estimate.provider,
        serving_endpoint: None,
        known_usd: Some(estimate.usd),
        provider_cost_usd: None,
    };
    let (cost_json, total) = cost_input.record();
    let payload = Json::object(vec![
        ("cost", cost_json),
        ("run_total_usd", Json::from(total.spent_usd())),
        ("session_total_usd", Json::from(total.spent_usd())),
    ]);
    RecordDraft::new(
        crate::store::EventType::BudgetTick,
        run_id,
        now_rfc3339,
        crate::store::Source::hutch("hutch:studio"),
        payload,
    )
    .with_session("studio")
}

/// Summarize current spend vs configured caps for UI meters.
pub fn spend_summary_json(store: &Store, config: &PolicyConfig, run_id: &str, now: &str) -> Json {
    let records = store.records().unwrap_or_default();
    let day = now.get(0..10).unwrap_or(now);
    let book = SpendBook::build(&records, run_id, day);
    Json::object(vec![
        ("run_spent_usd", Json::from(book.run.amount_usd)),
        ("day_spent_usd", Json::from(book.day.amount_usd)),
        (
            "pay_spent_usd",
            Json::from(
                book.by_class
                    .get(&ActionClass::Pay)
                    .and_then(|m| m.amount_usd),
            ),
        ),
        ("per_run_cap_usd", Json::from(config.caps.per_run_usd)),
        ("per_day_cap_usd", Json::from(config.caps.per_day_usd)),
        (
            "per_pay_cap_usd",
            Json::from(config.caps.for_class(ActionClass::Pay)),
        ),
    ])
}
