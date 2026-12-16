use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::channel::DaemonClient;

use super::{card, regret, settings};

const APPROVALS_TIMEOUT: Duration = Duration::from_secs(10);
const DETAIL_TIMEOUT: Duration = Duration::from_secs(5);

pub fn build_view(client: &DaemonClient, app_data: &Path) -> Result<Value, String> {
    let approvals = client
        .request_problem("GET", "/v1/approvals", None, APPROVALS_TIMEOUT)
        .map_err(|problem| problem.text())?;
    let list: Vec<Value> = approvals
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|approval| !private_run(approval))
        .collect();
    let rules = client
        .request_problem("GET", "/v1/standing-rules", None, DETAIL_TIMEOUT)
        .ok();
    let settings = settings::load(app_data)?;
    let details = fetch_details(client, &list);
    let (cards, skipped) = build_cards(&list, &details, &settings);
    let detail_values: Vec<Value> = details.into_values().flatten().collect();
    let regret = regret::compute(&detail_values, rules.as_ref(), now_secs());
    let brief_ids: Vec<Value> = cards
        .iter()
        .filter(|card| in_brief(card))
        .filter_map(|card| card.get("id").cloned())
        .collect();
    let pending = cards
        .iter()
        .filter(|card| card.get("state").and_then(Value::as_str) == Some("pending"))
        .count();
    let settled = cards.len() - pending;
    let settings_path = settings::path(app_data);
    Ok(json!({
        "available": true,
        "source": "transcript_store",
        "cards": cards,
        "skipped": skipped,
        "pending": pending,
        "settled": settled,
        "brief_ids": brief_ids,
        "settings": settings::to_json(&settings, &settings_path),
        "regret": regret,
    }))
}

fn private_run(approval: &Value) -> bool {
    approval
        .get("run_id")
        .and_then(Value::as_str)
        .is_some_and(|run_id| run_id.starts_with("private-"))
}

fn fetch_details(client: &DaemonClient, list: &[Value]) -> HashMap<String, Option<Value>> {
    let mut details: HashMap<String, Option<Value>> = HashMap::new();
    for approval in list {
        let Some(run_id) = approval.get("run_id").and_then(Value::as_str) else {
            continue;
        };
        if details.contains_key(run_id) {
            continue;
        }
        let path = format!("/v1/runs/{run_id}/detail");
        let detail = client
            .request_problem("GET", &path, None, DETAIL_TIMEOUT)
            .ok();
        details.insert(run_id.to_string(), detail);
    }
    details
}

fn build_cards(
    list: &[Value],
    details: &HashMap<String, Option<Value>>,
    settings: &settings::Settings,
) -> (Vec<Value>, Vec<Value>) {
    let mut cards = Vec::new();
    let mut skipped = Vec::new();
    for approval in list {
        let approval_id = approval
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let run_id = approval
            .get("run_id")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let detail = details.get(run_id).and_then(|item| item.as_ref());
        match detail {
            Some(detail) => match card::build_card(approval, detail, settings) {
                Ok(card) => cards.push(card),
                Err(reason) => skipped.push(json!({
                    "approval_id": approval_id,
                    "run_id": run_id,
                    "reason": reason,
                })),
            },
            None => skipped.push(json!({
                "approval_id": approval_id,
                "run_id": run_id,
                "reason": "the run detail could not be read from the transcript store",
            })),
        }
    }
    (cards, skipped)
}

fn in_brief(card: &Value) -> bool {
    let batched = card
        .get("batching")
        .and_then(|batching| batching.get("batched"))
        .and_then(Value::as_bool)
        == Some(true);
    if !batched {
        return false;
    }
    matches!(
        card.get("state").and_then(Value::as_str),
        Some("pending" | "expired")
    )
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}
