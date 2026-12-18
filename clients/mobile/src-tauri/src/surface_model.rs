//! Pure content-free snapshot derivation for S3.6 surfaces.
//!
//! Pending approvals are counted from each parked run's `pending_approval_id`
//! in the fast `GET /v1/runs?limit=20` projection rather than the approval
//! queue route, which projects every store record and took 13 seconds live.
//! Proof approvals (no run) stay off the phone surfaces.

use serde_json::Value;

/// Build one content-free snapshot update from the run list and spend rollup.
pub fn build_update(runs: &Value, spend: &Value, now_ms: u64) -> hutch_push::SurfaceUpdateRequest {
    let approval_ids = approval_ids(runs);
    let tracked = tracked_run(runs);
    let (run_id, run_status, cost_known, cost_usd) = match tracked {
        Some(run) => run_fields(&run),
        None => (None, None, false, None),
    };
    let (spent_today_known, spent_today_usd) = spent_today(spend, now_ms);
    hutch_push::SurfaceUpdateRequest {
        approval_count: approval_ids.len() as u32,
        approval_id: approval_ids.into_iter().next(),
        run_id,
        run_status,
        cost_known,
        cost_usd,
        spent_today_known,
        spent_today_usd,
    }
}

/// Pending approval ids from public parked runs only.
pub(crate) fn approval_ids(runs: &Value) -> Vec<String> {
    runs.as_array()
        .map(|items| {
            items
                .iter()
                .filter(|run| {
                    run.get("state").and_then(Value::as_str) == Some("waiting_approval")
                        && run.get("terminal").and_then(Value::as_bool) != Some(true)
                })
                .filter_map(|run| run.get("pending_approval_id").and_then(Value::as_str))
                .filter(|id| !id.starts_with("private-"))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn tracked_run(runs: &Value) -> Option<Value> {
    let items = runs.as_array()?;
    let active = items.iter().filter(|run| is_tracked_state(run)).cloned();
    let mut waiting: Option<Value> = None;
    let mut working: Option<Value> = None;
    for run in active {
        match run.get("state").and_then(Value::as_str) {
            Some("waiting_approval") if waiting.is_none() => waiting = Some(run),
            Some("queued" | "starting" | "running" | "cancelling") if working.is_none() => {
                working = Some(run)
            }
            _ => {}
        }
    }
    waiting.or(working)
}

fn is_tracked_state(run: &Value) -> bool {
    if run.get("terminal").and_then(Value::as_bool) == Some(true) {
        return false;
    }
    let id = run.get("id").and_then(Value::as_str).unwrap_or("");
    !id.is_empty() && !id.starts_with("private-")
}

fn run_fields(run: &Value) -> (Option<String>, Option<String>, bool, Option<f64>) {
    let id = run.get("id").and_then(Value::as_str).map(str::to_string);
    let state = run.get("state").and_then(Value::as_str).unwrap_or("");
    let status = match state {
        "waiting_approval" => Some("needs_you".to_string()),
        "queued" | "starting" | "running" | "cancelling" => Some("working".to_string()),
        _ => None,
    };
    let cost = run.get("cost");
    let known = cost
        .and_then(|value| value.get("known"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let amount = cost
        .and_then(|value| value.get("amount_usd"))
        .and_then(Value::as_f64)
        .filter(|_| known);
    (id, status, known && amount.is_some(), amount)
}

fn spent_today(spend: &Value, now_ms: u64) -> (bool, Option<f64>) {
    let available = spend
        .get("available")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !available {
        return (false, None);
    }
    let today = utc_date(now_ms);
    if let Some(days) = spend.get("days").and_then(Value::as_array) {
        for day in days {
            if day.get("scope_id").and_then(Value::as_str) == Some(today.as_str())
                && day.get("known").and_then(Value::as_bool) == Some(true)
            {
                let amount = day.get("spent_usd").and_then(Value::as_f64);
                return (amount.is_some(), amount);
            }
        }
    }
    let totals_known = spend
        .pointer("/totals/known")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if totals_known {
        return (true, Some(0.0));
    }
    (false, None)
}

/// Format a UTC date `YYYY-MM-DD` without adding a calendar dependency.
pub(crate) fn utc_date(now_ms: u64) -> String {
    let days = (now_ms / 86_400_000) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(id: &str, state: &str, terminal: bool, known: bool, amount: Value) -> Value {
        json!({
            "id": id,
            "state": state,
            "terminal": terminal,
            "prompt": "private prompt never read",
            "bot_id": "private-bot-name",
            "cost": {"known": known, "amount_usd": amount}
        })
    }

    fn spend(days: Value) -> Value {
        json!({"available": true, "days": days, "totals": {"known": true}})
    }

    #[test]
    fn waiting_run_is_preferred_and_only_cost_numbers_survive() {
        let mut parked = run("run-parked", "waiting_approval", false, true, json!(0.12));
        parked["pending_approval_id"] = json!("hutch-approval-1");
        parked["summary"] = json!("secret");
        let runs = json!([
            run("run-running", "running", false, true, json!(0.31)),
            parked,
            run("run-done", "completed", true, true, json!(0.04))
        ]);
        let update = build_update(&runs, &spend(json!([])), 1_797_500_000_000);
        assert_eq!(update.run_id.as_deref(), Some("run-parked"));
        assert_eq!(update.run_status.as_deref(), Some("needs_you"));
        assert!(update.cost_known);
        assert_eq!(update.cost_usd, Some(0.12));
        assert_eq!(update.approval_count, 1);
        assert_eq!(update.approval_id.as_deref(), Some("hutch-approval-1"));
        let serialized = serde_json::to_string(&update).expect("json");
        assert!(!serialized.contains("private prompt"));
        assert!(!serialized.contains("private-bot-name"));
        assert!(!serialized.contains("secret"));
    }

    #[test]
    fn terminal_runs_clear_the_tracked_surface() {
        let runs = json!([run("run-done", "completed", true, true, json!(0.04))]);
        let update = build_update(&runs, &json!({"available": false}), 0);
        assert_eq!(update.run_id, None);
        assert_eq!(update.run_status, None);
        assert!(!update.cost_known);
        assert_eq!(update.approval_count, 0);
    }

    #[test]
    fn unknown_cost_is_never_reported_as_zero() {
        let runs = json!([run("run-running", "running", false, false, Value::Null)]);
        let update = build_update(&runs, &json!({"available": false}), 0);
        assert!(!update.cost_known);
        assert_eq!(update.cost_usd, None);
    }

    #[test]
    fn private_runs_and_approvals_never_enter_a_snapshot() {
        let mut private_run = run("private-run-1", "waiting_approval", false, true, json!(0.2));
        private_run["pending_approval_id"] = json!("private-approval-1");
        let runs = json!([private_run]);
        let update = build_update(&runs, &spend(json!([])), 0);
        assert_eq!(update.run_id, None);
        assert_eq!(update.approval_count, 0);
        assert_eq!(update.approval_id, None);
    }

    #[test]
    fn spent_today_matches_the_utc_day_bucket() {
        let day = utc_date(1_797_500_000_000);
        let value = spend(json!([
            {"scope_id": "2020-01-01", "known": true, "spent_usd": 9.99},
            {"scope_id": day, "known": true, "spent_usd": 0.42}
        ]));
        let (known, amount) = spent_today(&value, 1_797_500_000_000);
        assert!(known);
        assert_eq!(amount, Some(0.42));
        let (known, amount) = spent_today(&spend(json!([])), 1_797_500_000_000);
        assert!(known);
        assert_eq!(amount, Some(0.0));
    }

    #[test]
    fn utc_date_handles_epoch_and_leap_day() {
        assert_eq!(utc_date(0), "1970-01-01");
        assert_eq!(utc_date(951_782_400_000), "2000-02-29");
    }
}
