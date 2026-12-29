use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::channel::DaemonClient;

use super::{card, compact, regret, settings, shot};

const APPROVALS_TIMEOUT: Duration = Duration::from_secs(10);
const DETAIL_TIMEOUT: Duration = Duration::from_secs(5);

pub fn build_view(
    client: &DaemonClient,
    app_data: &Path,
    scope: Option<&str>,
    focus: Option<&str>,
) -> Result<Value, String> {
    let list = fetch_approvals(client, scope)?;
    let rules = if matches!(scope, Some("pending" | "brief")) {
        None
    } else {
        client.get_cached("/v1/standing-rules", DETAIL_TIMEOUT).ok()
    };
    let settings = settings::load(app_data)?;
    let details = fetch_details(client, &list, focus);
    let (mut cards, skipped) = build_cards(&list, &details, &settings);
    shot::attach(client, &mut cards);
    let grants = client
        .get_cached("/v1/computer/grants", DETAIL_TIMEOUT)
        .unwrap_or(Value::Array(Vec::new()));
    let regret = regret::compute(&list, rules.as_ref(), now_secs());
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
        "grants": grants,
        "skipped": skipped,
        "pending": pending,
        "settled": settled,
        "brief_ids": brief_ids,
        "settings": settings::to_json(&settings, &settings_path),
        "regret": regret,
    }))
}

fn fetch_approvals(client: &DaemonClient, scope: Option<&str>) -> Result<Vec<Value>, String> {
    let paths: &[&str] = match scope {
        Some("pending") => &["/v1/approvals?state=pending"],
        Some("brief") => &["/v1/approvals?state=pending", "/v1/approvals?state=expired"],
        _ => &["/v1/approvals"],
    };
    let mut list = Vec::new();
    for path in paths {
        let response = client.get_cached(path, APPROVALS_TIMEOUT)?;
        if let Some(items) = response.as_array() {
            list.extend(items.iter().cloned());
        }
    }
    list.sort_by(|left, right| {
        let left = left
            .get("requested_at")
            .and_then(Value::as_str)
            .unwrap_or("");
        let right = right
            .get("requested_at")
            .and_then(Value::as_str)
            .unwrap_or("");
        left.cmp(right)
    });
    Ok(list
        .into_iter()
        .filter(|approval| !private_run(approval))
        .collect())
}

fn private_run(approval: &Value) -> bool {
    approval
        .get("run_id")
        .and_then(Value::as_str)
        .is_some_and(|run_id| run_id.starts_with("private-"))
}

fn needs_detail(approval: &Value, focus: Option<&str>) -> bool {
    let state = approval
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("pending");
    if state == "pending" {
        return true;
    }
    focus.is_some_and(|wanted| approval.get("id").and_then(Value::as_str) == Some(wanted))
}

fn fetch_details(
    client: &DaemonClient,
    list: &[Value],
    focus: Option<&str>,
) -> HashMap<String, Option<Value>> {
    let mut details: HashMap<String, Option<Value>> = HashMap::new();
    for approval in list {
        if !needs_detail(approval, focus) {
            continue;
        }
        let Some(run_id) = approval.get("run_id").and_then(Value::as_str) else {
            continue;
        };
        if details.contains_key(run_id) {
            continue;
        }
        let path = format!("/v1/runs/{run_id}/detail");
        let detail = client.get_cached(&path, DETAIL_TIMEOUT).ok();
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
            None if is_settled(approval) => cards.push(compact::build(approval, settings)),
            None => skipped.push(json!({
                "approval_id": approval_id,
                "run_id": run_id,
                "reason": "the run detail could not be read from the transcript store",
            })),
        }
    }
    (cards, skipped)
}

fn is_settled(approval: &Value) -> bool {
    approval
        .get("state")
        .and_then(Value::as_str)
        .is_some_and(|state| state != "pending")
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
