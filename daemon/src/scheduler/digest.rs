use std::collections::BTreeSet;

use crate::json::Json;
use crate::policy::{Approval, ApprovalState};
use crate::store::{Store, Total};

use super::clock::format_utc;
use super::digest_run;
use super::records;

pub struct DigestWindow {
    pub scheduled_for: String,
    pub scheduled_for_local: String,
    pub timezone: String,
    pub generated_at: String,
    pub skipped_occurrences: usize,
    pub start_epoch: i64,
    pub end_epoch: i64,
}

struct RunSpend {
    run_id: String,
    total: Total,
    unknown: bool,
}

pub fn build(records: &[Json], window: &DigestWindow) -> Result<Json, String> {
    let mut refs = BTreeSet::new();
    let mut runs_json = Vec::new();
    let mut failed_json = Vec::new();
    let mut spend_runs = Vec::new();
    for start in records
        .iter()
        .filter(|record| record.get("type").and_then(Json::as_str) == Some("run.started"))
    {
        let Some(run_id) = start.get("run_id").and_then(Json::as_str) else {
            continue;
        };
        let run_records: Vec<&Json> = records
            .iter()
            .filter(|record| record.get("run_id").and_then(Json::as_str) == Some(run_id))
            .collect();
        if !digest_run::in_window(&run_records, window)? {
            continue;
        }
        let built = digest_run::build_run(run_id, start, &run_records, &window.generated_at)?;
        collect_refs(&built.item, &mut refs);
        push_failure(&mut failed_json, &built.item, &mut refs);
        spend_runs.push(RunSpend {
            run_id: run_id.to_string(),
            unknown: built.unknown,
            total: built.total,
        });
        runs_json.push(built.item);
    }
    let parked_json = collect_parked(records, window, &mut refs);
    let entries = vec![
        (
            "digest_id",
            Json::string(format!("digest:{}", window.scheduled_for)),
        ),
        ("scheduled_for", Json::string(&window.scheduled_for)),
        (
            "scheduled_for_local",
            Json::string(&window.scheduled_for_local),
        ),
        ("timezone", Json::string(&window.timezone)),
        ("generated_at", Json::string(&window.generated_at)),
        (
            "skipped_occurrences",
            Json::from(window.skipped_occurrences),
        ),
        ("window_start", Json::string(format_utc(window.start_epoch))),
        ("window_end", Json::string(format_utc(window.end_epoch))),
        ("runs", Json::Array(runs_json)),
        ("spend", aggregate_spend(&spend_runs)),
        ("parked", Json::Array(parked_json)),
        ("failed_or_interrupted", Json::Array(failed_json)),
        (
            "records",
            Json::Array(refs.into_iter().map(Json::from).collect()),
        ),
    ];
    Ok(Json::object(entries))
}

pub fn latest(store: &Store) -> Result<Option<Json>, String> {
    let records = store.records().map_err(|error| error.to_string())?;
    Ok(records::digest_records(&records)
        .last()
        .and_then(|record| records::raw(record).cloned()))
}

fn collect_refs(item: &Json, refs: &mut BTreeSet<u64>) {
    for seq in item
        .get("records")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(Json::as_u64)
    {
        refs.insert(seq);
    }
}

fn collect_parked(records: &[Json], window: &DigestWindow, refs: &mut BTreeSet<u64>) -> Vec<Json> {
    let mut parked = Vec::new();
    for approval in crate::policy::project_approvals(records, &window.generated_at) {
        if approval.state == ApprovalState::Pending {
            refs.insert(approval.store_seq);
            parked.push(approval_item(&approval));
        }
    }
    parked
}

fn aggregate_spend(runs: &[RunSpend]) -> Json {
    let mut total = Total::new();
    let mut unknown_runs = Vec::new();
    for run in runs {
        total = total.merged(run.total);
        if run.unknown {
            unknown_runs.push(Json::string(&run.run_id));
        }
    }
    let known = total.pricing_available() && unknown_runs.is_empty();
    let amount = if known {
        total.spent_usd().map(Json::from).unwrap_or(Json::Null)
    } else {
        Json::Null
    };
    Json::object(vec![
        ("known", Json::from(known)),
        ("amount_usd", amount),
        (
            "basis",
            Json::string(if known { "hutch_computed" } else { "unknown" }),
        ),
        ("priced_tokens", Json::from(total.priced_tokens)),
        ("unpriced_tokens", Json::from(total.unpriced_tokens)),
        ("pricing_available", Json::from(known)),
        ("unknown_runs", Json::Array(unknown_runs)),
    ])
}

fn push_failure(failed: &mut Vec<Json>, item: &Json, refs: &mut BTreeSet<u64>) {
    let state = item.get("state").and_then(Json::as_str).unwrap_or("");
    if state != "failed" && state != "interrupted" {
        return;
    }
    let records: Vec<Json> = item
        .get("records")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    for seq in &records {
        if let Some(seq) = seq.as_u64() {
            refs.insert(seq);
        }
    }
    failed.push(Json::object(vec![
        ("run_id", item.get("run_id").cloned().unwrap_or(Json::Null)),
        ("state", Json::string(state)),
        (
            "stop_reason",
            item.get("stop_reason").cloned().unwrap_or(Json::Null),
        ),
        (
            "ended_at",
            item.get("ended_at").cloned().unwrap_or(Json::Null),
        ),
        (
            "interrupted_detail",
            item.get("interrupted_detail")
                .cloned()
                .unwrap_or(Json::Null),
        ),
        ("records", Json::Array(records)),
    ]));
}

fn approval_item(approval: &Approval) -> Json {
    let cost = Json::object(vec![
        ("known", Json::from(approval.cost_so_far.known)),
        (
            "amount_usd",
            approval
                .cost_so_far
                .amount_usd
                .map(Json::from)
                .unwrap_or(Json::Null),
        ),
        ("basis", Json::string(approval.cost_so_far.basis.as_str())),
    ]);
    Json::object(vec![
        ("approval_id", Json::string(&approval.id)),
        ("run_id", Json::string(&approval.run_id)),
        ("action_class", Json::string(&approval.action_class)),
        ("action_tool", Json::string(&approval.action_tool)),
        ("target_kind", Json::string(&approval.target_kind)),
        ("target_value", Json::string(&approval.target_value)),
        ("summary", Json::string(&approval.summary)),
        ("requested_at", Json::string(&approval.requested_at)),
        ("expires_at", Json::string(&approval.expires_at)),
        ("cost_so_far", cost),
        ("records", Json::Array(vec![Json::from(approval.store_seq)])),
    ])
}

#[cfg(test)]
mod tests {
    use super::super::clock::parse_utc;
    use super::*;

    fn record(
        seq: u64,
        kind: &str,
        run_id: &str,
        stamp: &str,
        source_ref: &str,
        payload: Json,
    ) -> Json {
        Json::object(vec![
            ("store_seq", Json::from(seq)),
            ("type", Json::string(kind)),
            ("run_id", Json::string(run_id)),
            ("occurred_at", Json::string(stamp)),
            (
                "source",
                Json::object(vec![("ref", Json::string(source_ref))]),
            ),
            ("payload", payload),
        ])
    }

    fn started(seq: u64, run_id: &str) -> Json {
        record(
            seq,
            "run.started",
            run_id,
            "2026-12-16T10:00:00Z",
            "schedule:alpha",
            Json::object(vec![
                ("bot_id", Json::string("alpha")),
                ("prompt", Json::string("job")),
            ]),
        )
    }

    fn ended(seq: u64, run_id: &str, source_ref: &str, stamp: &str) -> Json {
        record(
            seq,
            "run.ended",
            run_id,
            stamp,
            source_ref,
            Json::object(vec![
                ("stop_reason", Json::string("error")),
                ("ended_at", Json::string(stamp)),
                ("content", Json::string("partial")),
            ]),
        )
    }

    fn interrupted(seq: u64, run_id: &str) -> Json {
        record(
            seq,
            "run.interrupted",
            run_id,
            "2026-12-16T10:05:00Z",
            "supervisor",
            Json::object(vec![
                ("detail", Json::string("daemon crashed mid-run")),
                ("ended_at", Json::string("2026-12-16T10:05:00Z")),
            ]),
        )
    }

    fn unpriced_tick(seq: u64, run_id: &str) -> Json {
        record(
            seq,
            "budget.tick",
            run_id,
            "2026-12-16T10:01:00Z",
            "router",
            Json::object(vec![(
                "cost",
                Json::object(vec![
                    ("computed_usd", Json::Null),
                    ("priced_tokens", Json::from(0u64)),
                    ("unpriced_tokens", Json::from(12u64)),
                    ("pricing_available", Json::from(false)),
                ]),
            )]),
        )
    }

    #[test]
    fn digest_reports_failed_and_interrupted_runs_and_keeps_unknown_spend_unknown() {
        let records = vec![
            started(1, "run-failed"),
            ended(2, "run-failed", "supervisor:failed", "2026-12-16T10:02:00Z"),
            started(3, "run-interrupted"),
            unpriced_tick(4, "run-interrupted"),
            interrupted(5, "run-interrupted"),
            ended(
                6,
                "run-interrupted",
                "supervisor:interrupted",
                "2026-12-16T10:05:00Z",
            ),
        ];
        let window = DigestWindow {
            scheduled_for: "2026-12-16T14:00:00Z".to_string(),
            scheduled_for_local: "2026-12-16T07:00:00".to_string(),
            timezone: "America/Vancouver".to_string(),
            generated_at: "2026-12-16T14:00:00Z".to_string(),
            skipped_occurrences: 0,
            start_epoch: parse_utc("2026-12-15T14:00:00Z").expect("start"),
            end_epoch: parse_utc("2026-12-16T14:00:00Z").expect("end"),
        };
        let digest = build(&records, &window).expect("digest");
        assert_failed(&digest);
        assert_unknown(&digest);
        let refs = digest
            .get("records")
            .and_then(Json::as_array)
            .expect("refs");
        for seq in 1..=6u64 {
            assert!(
                refs.iter().any(|value| value.as_u64() == Some(seq)),
                "digest omitted record {seq}"
            );
        }
    }

    fn assert_failed(digest: &Json) {
        let failed = digest
            .get("failed_or_interrupted")
            .and_then(Json::as_array)
            .expect("failed");
        assert_eq!(failed.len(), 2);
        assert!(failed.iter().any(|item| {
            item.get("run_id").and_then(Json::as_str) == Some("run-failed")
                && item.get("state").and_then(Json::as_str) == Some("failed")
        }));
        assert!(failed.iter().any(|item| {
            item.get("run_id").and_then(Json::as_str) == Some("run-interrupted")
                && item.get("state").and_then(Json::as_str) == Some("interrupted")
                && item.get("interrupted_detail").and_then(Json::as_str)
                    == Some("daemon crashed mid-run")
        }));
    }

    fn assert_unknown(digest: &Json) {
        let runs = digest.get("runs").and_then(Json::as_array).expect("runs");
        assert_eq!(runs.len(), 2);
        for run in runs {
            let spent = run.get("spent").expect("spent");
            assert_eq!(spent.get("known").and_then(Json::as_bool), Some(false));
            assert_eq!(spent.get("amount_usd"), Some(&Json::Null));
        }
        let spend = digest.get("spend").expect("spend");
        assert_eq!(spend.get("known").and_then(Json::as_bool), Some(false));
        assert_eq!(spend.get("amount_usd"), Some(&Json::Null));
        let unknown = spend
            .get("unknown_runs")
            .and_then(Json::as_array)
            .expect("unknown");
        assert_eq!(unknown.len(), 2);
    }
}
