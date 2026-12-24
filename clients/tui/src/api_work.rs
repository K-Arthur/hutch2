use std::collections::BTreeMap;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::model::{BotView, CapsView, Problem, RunDetail, RunSummary, SpendSummary};
use crate::work::approval::{ApprovalView, decision_body};
use crate::work::feed::FeedInstructionsView;
use crate::work::rules::StandingRule;
use crate::work::spend;

const QUERY_TIMEOUT: Duration = Duration::from_secs(3);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

pub fn decision_key(approval_id: &str, decision: &str) -> String {
    format!(
        "hutch-tui-decision-{approval_id}-{decision}-{}",
        crate::api::idempotency_key()
    )
}

pub fn change_key(kind: &str, target: &str) -> String {
    format!(
        "hutch-tui-{kind}-{target}-{}",
        crate::api::idempotency_key()
    )
}

pub fn export_session(
    client: &DaemonClient,
    request: &crate::work::export::ExportSessionRequest<'_>,
) -> Result<Value, Problem> {
    let body = json!({
        "format": request.format,
        "run_ids": request.run_ids,
        "session": {
            "id": request.chat_id,
            "title": request.title,
            "kind": request.kind,
            "assistant_id": "default",
            "assistant_name": "Hutch",
        },
        "allow_live_private": request.allow_live_private,
    });
    client.post(
        "/v1/exports/transcript",
        Some(&body),
        Duration::from_secs(30),
    )
}

pub fn fetch_approvals(client: &DaemonClient) -> Result<Vec<ApprovalView>, Problem> {
    decode(client.get("/v1/approvals", QUERY_TIMEOUT)?)
}

pub fn fetch_rules(client: &DaemonClient) -> Result<Vec<StandingRule>, Problem> {
    decode(client.get("/v1/standing-rules", QUERY_TIMEOUT)?)
}

pub fn decide_approval(
    client: &DaemonClient,
    approval: &ApprovalView,
    decision: &str,
    key: &str,
) -> Result<ApprovalView, Problem> {
    let path = format!("/v1/approvals/{}/decision", approval.id);
    let body = decision_body(approval, decision);
    decode(client.post_keyed(&path, Some(&body), WRITE_TIMEOUT, key)?)
}

pub fn revoke_rule(
    client: &DaemonClient,
    rule_id: &str,
    key: &str,
) -> Result<StandingRule, Problem> {
    let path = format!("/v1/standing-rules/{rule_id}/revoke");
    decode(client.post_keyed(&path, Some(&json!({})), WRITE_TIMEOUT, key)?)
}

pub fn edit_rule(
    client: &DaemonClient,
    rule_id: &str,
    patch: &Value,
    key: &str,
) -> Result<StandingRule, Problem> {
    let path = format!("/v1/standing-rules/{rule_id}");
    decode(client.patch_keyed(&path, Some(patch), WRITE_TIMEOUT, key)?)
}

pub fn update_caps(client: &DaemonClient, caps: &Value, key: &str) -> Result<CapsView, Problem> {
    decode(client.put_keyed("/v1/policy/caps", Some(caps), WRITE_TIMEOUT, key)?)
}

pub fn update_bot_model(
    client: &DaemonClient,
    bot_id: &str,
    provider: &str,
    model: &str,
    persistent: bool,
    key: &str,
) -> Result<BotView, Problem> {
    let body = json!({
        "model": {
            "sticky": true,
            "provider": provider,
            "model": model,
            "persistent": persistent
        }
    });
    decode(client.patch_keyed(
        &format!("/v1/bots/{bot_id}"),
        Some(&body),
        WRITE_TIMEOUT,
        key,
    )?)
}

pub fn patch_bot(
    client: &DaemonClient,
    bot_id: &str,
    patch: &Value,
    key: &str,
) -> Result<BotView, Problem> {
    decode(client.patch_keyed(
        &format!("/v1/bots/{bot_id}"),
        Some(patch),
        WRITE_TIMEOUT,
        key,
    )?)
}

pub fn create_bot(client: &DaemonClient, body: &Value, key: &str) -> Result<BotView, Problem> {
    decode(client.post_keyed("/v1/bots", Some(body), WRITE_TIMEOUT, key)?)
}

pub fn fetch_feed_instructions(client: &DaemonClient) -> Result<FeedInstructionsView, Problem> {
    decode(client.get("/v1/feed/instructions", QUERY_TIMEOUT)?)
}

pub fn save_feed_instructions(
    client: &DaemonClient,
    content: &str,
    label: Option<&str>,
) -> Result<FeedInstructionsView, Problem> {
    let mut body = json!({ "content": content });
    if let Some(label) = label.filter(|value| !value.trim().is_empty()) {
        body["label"] = json!(label.trim());
    }
    decode(client.put("/v1/feed/instructions", Some(&body), WRITE_TIMEOUT)?)
}

pub fn restore_feed_instructions(
    client: &DaemonClient,
    version_id: &str,
) -> Result<FeedInstructionsView, Problem> {
    let body = json!({ "version_id": version_id });
    decode(client.post("/v1/feed/instructions/restore", Some(&body), WRITE_TIMEOUT)?)
}

pub fn spend_summary(
    runs: &[RunSummary],
    details: &BTreeMap<String, RunDetail>,
    caps: Option<&CapsView>,
    today: &str,
) -> SpendSummary {
    let view = spend::compute_spend(runs, details, caps, today);
    SpendSummary {
        today_usd: if view.today.known {
            view.today.amount_usd
        } else {
            None
        },
        today_unknown: !view.today.known,
        day_cap_usd: view.day_cap_usd,
        cost_records: view.today.records,
        unpriced_records: view.today.unpriced_records,
    }
}

fn decode<T: DeserializeOwned>(value: Value) -> Result<T, Problem> {
    serde_json::from_value(value)
        .map_err(|error| Problem::new(0, "invalid_payload", error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idempotency_keys_are_distinct_and_long_enough() {
        let first = decision_key("a-1", "approve_once");
        let second = decision_key("a-1", "approve_once");
        assert!(first.len() >= 8);
        assert_ne!(first, second);
        assert!(change_key("caps", "policy").len() >= 8);
    }
}
