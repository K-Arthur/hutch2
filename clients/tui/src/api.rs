use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::channel::DaemonClient;
use crate::model::{
    BotView, CapsView, ConnectResult, DaemonStatus, Problem, ProviderKeys, RunDetail, RunSummary,
    SetupView, SpendSummary, WorkspaceResult,
};
use crate::work::private::PrivateModelView;

static ACTION_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn idempotency_key() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let count = ACTION_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("hutch-tui-{}-{millis}-{count}", std::process::id())
}

pub fn fetch_status(client: &DaemonClient) -> Result<DaemonStatus, Problem> {
    decode(client.get("/v1/daemon/status", Duration::from_secs(2))?)
}

pub fn fetch_default_bot(client: &DaemonClient) -> Result<BotView, Problem> {
    decode(client.get("/v1/bots/default", Duration::from_secs(2))?)
}

pub fn fetch_bots(client: &DaemonClient) -> Result<Vec<BotView>, Problem> {
    decode(client.get("/v1/bots", Duration::from_secs(2))?)
}

pub fn fetch_providers(client: &DaemonClient) -> Result<ProviderKeys, Problem> {
    let mut keys: ProviderKeys = decode(client.get("/v1/providers/keys", Duration::from_secs(2))?)?;
    // The catalog calls are separate from the configured key records so an
    // older daemon still renders keys while a newer daemon shows live state.
    let model = client.get("/v1/providers", Duration::from_secs(2)).ok();
    let media = client
        .get("/v1/media/providers", Duration::from_secs(2))
        .ok();
    let websearch = client.get("/v1/websearch", Duration::from_secs(2)).ok();
    keys.catalog = serde_json::json!({
        "model": model,
        "media": media,
        "websearch": websearch,
    });
    Ok(keys)
}

pub fn fetch_caps(client: &DaemonClient) -> Result<CapsView, Problem> {
    decode(client.get("/v1/policy/caps", Duration::from_secs(2))?)
}

pub fn fetch_brief(client: &DaemonClient) -> Result<Value, Problem> {
    client.get("/v1/brief", Duration::from_secs(3))
}

pub fn fetch_digest(client: &DaemonClient) -> Result<Value, Problem> {
    client.get("/v1/digest", Duration::from_secs(3))
}

pub fn fetch_runs(client: &DaemonClient, limit: u32) -> Result<Vec<RunSummary>, Problem> {
    let path = format!("/v1/runs?limit={}", limit.clamp(1, 200));
    decode(client.get(&path, Duration::from_secs(3))?)
}

pub fn fetch_detail(client: &DaemonClient, run_id: &str) -> Result<RunDetail, Problem> {
    decode(client.get(&format!("/v1/runs/{run_id}/detail"), Duration::from_secs(3))?)
}

pub fn start_daemon(client: &DaemonClient) -> Result<DaemonStatus, Problem> {
    decode(client.post(
        "/v1/daemon/start",
        Some(&json!({})),
        Duration::from_secs(30),
    )?)
}

pub fn stop_daemon(client: &DaemonClient) -> Result<DaemonStatus, Problem> {
    decode(client.post("/v1/daemon/stop", Some(&json!({})), Duration::from_secs(30))?)
}

/// How long the shutdown request may take before it is given up on.
pub const SHUTDOWN_REQUEST_TIMEOUT: Duration = Duration::from_secs(8);

pub fn shutdown_daemon(client: &DaemonClient) -> Result<(), Problem> {
    let _ = client.post(
        "/v1/daemon/shutdown",
        Some(&json!({})),
        SHUTDOWN_REQUEST_TIMEOUT,
    )?;
    Ok(())
}

pub fn start_run(
    client: &DaemonClient,
    prompt: &str,
    bot_id: &str,
    persistent: bool,
) -> Result<RunSummary, Problem> {
    let body = json!({ "prompt": prompt, "bot_id": bot_id, "persistent": persistent });
    decode(client.post("/v1/runs", Some(&body), Duration::from_secs(20))?)
}

pub fn fetch_private_model(
    client: &DaemonClient,
    bot_id: &str,
    provider: Option<&str>,
    model: Option<&str>,
) -> Result<PrivateModelView, Problem> {
    let mut path = format!("/v1/private/model?bot_id={}", encode_query(bot_id));
    if let Some(provider) = provider.filter(|value| !value.trim().is_empty()) {
        path.push_str("&provider=");
        path.push_str(&encode_query(provider));
    }
    if let Some(model) = model.filter(|value| !value.trim().is_empty()) {
        path.push_str("&model=");
        path.push_str(&encode_query(model));
    }
    decode(client.get(&path, Duration::from_secs(3))?)
}

pub fn start_private_run(
    client: &DaemonClient,
    prompt: &str,
    bot_id: &str,
    provider: &str,
    model: &str,
) -> Result<RunSummary, Problem> {
    let body = json!({
        "prompt": prompt,
        "bot_id": bot_id,
        "private": true,
        "provider": provider,
        "model_override": model,
    });
    decode(client.post("/v1/runs", Some(&body), Duration::from_secs(20))?)
}

pub(crate) fn encode_query(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn cancel_run(client: &DaemonClient, run_id: &str) -> Result<RunSummary, Problem> {
    decode(client.post(
        &format!("/v1/runs/{run_id}/cancel"),
        Some(&json!({})),
        Duration::from_secs(10),
    )?)
}

pub fn rename_bot(client: &DaemonClient, bot_id: &str, name: &str) -> Result<BotView, Problem> {
    let body = json!({ "name": name });
    decode(client.patch(
        &format!("/v1/bots/{bot_id}"),
        Some(&body),
        Duration::from_secs(5),
    )?)
}

pub fn fetch_setup(client: &DaemonClient) -> Result<SetupView, Problem> {
    decode(client.get("/v1/setup", Duration::from_secs(3))?)
}

pub fn connect_provider_key(
    client: &DaemonClient,
    provider: &str,
    key: &str,
) -> Result<ConnectResult, Problem> {
    let body = json!({ "provider": provider, "key": key });
    decode(client.post(
        "/v1/setup/provider/key",
        Some(&body),
        Duration::from_secs(120),
    )?)
}

pub fn probe_local_model(client: &DaemonClient, provider: &str) -> Result<ConnectResult, Problem> {
    let body = json!({ "provider": provider });
    decode(client.post(
        "/v1/setup/provider/local",
        Some(&body),
        Duration::from_secs(30),
    )?)
}

pub fn connect_local_model(
    client: &DaemonClient,
    provider: &str,
    model: &str,
) -> Result<ConnectResult, Problem> {
    let body = json!({ "provider": provider, "model": model });
    decode(client.post(
        "/v1/setup/provider/local",
        Some(&body),
        Duration::from_secs(180),
    )?)
}

pub fn set_workspace(client: &DaemonClient, path: &str) -> Result<WorkspaceResult, Problem> {
    let body = json!({ "path": path });
    decode(client.post("/v1/setup/workspace", Some(&body), Duration::from_secs(10))?)
}

pub fn create_main_bot(client: &DaemonClient, name: &str) -> Result<BotView, Problem> {
    let body = json!({ "name": name });
    decode(client.post("/v1/setup/bot", Some(&body), Duration::from_secs(10))?)
}

pub fn fetch_spend(
    client: &DaemonClient,
    runs: &[RunSummary],
    caps: Option<&CapsView>,
) -> Result<SpendSummary, Problem> {
    let today = today_utc();
    let mut details = Vec::new();
    for run in runs.iter().filter(|run| is_today(run, &today)) {
        if run.id.is_empty() {
            continue;
        }
        details.push(fetch_detail(client, &run.id)?);
    }
    Ok(aggregate_spend(&details, caps, &today))
}

pub fn aggregate_spend(
    details: &[RunDetail],
    caps: Option<&CapsView>,
    today: &str,
) -> SpendSummary {
    let mut pico: i64 = 0;
    let mut cost_records = 0usize;
    let mut unpriced_records = 0usize;
    let mut unknown = false;
    for detail in details {
        for event in &detail.events {
            if event.get("type").and_then(Value::as_str) != Some("budget.tick") {
                continue;
            }
            let occurred = event
                .get("occurred_at")
                .and_then(Value::as_str)
                .unwrap_or("");
            if !occurred.starts_with(today) {
                continue;
            }
            let Some(cost) = event.get("payload").and_then(|payload| payload.get("cost")) else {
                continue;
            };
            cost_records += 1;
            let priced = cost
                .get("pricing_available")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let unpriced = cost
                .get("unpriced_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            if !priced || unpriced > 0 {
                unknown = true;
            }
            if !priced || unpriced > 0 {
                unpriced_records += 1;
            }
            if let Some(amount) = cost.get("computed_usd").and_then(Value::as_f64) {
                pico = pico.saturating_add((amount * 1_000_000_000_000.0).round() as i64);
            }
        }
    }
    let missing = cost_records == 0;
    SpendSummary {
        today_usd: if unknown || missing {
            None
        } else {
            Some(pico as f64 / 1_000_000_000_000.0)
        },
        today_unknown: unknown || missing,
        day_cap_usd: caps
            .filter(|view| view.available)
            .and_then(|view| view.caps.per_day_usd),
        cost_records,
        unpriced_records,
    }
}

pub fn today_utc() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    let days = seconds.div_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    (
        year + if month <= 2 { 1 } else { 0 },
        month as u32,
        day as u32,
    )
}

pub fn is_today(run: &RunSummary, today: &str) -> bool {
    run.created_at.starts_with(today)
        || run
            .started_at
            .as_deref()
            .is_some_and(|value| value.starts_with(today))
        || run
            .ended_at
            .as_deref()
            .is_some_and(|value| value.starts_with(today))
}

fn decode<T: DeserializeOwned>(value: Value) -> Result<T, Problem> {
    serde_json::from_value(value)
        .map_err(|error| Problem::new(0, "invalid_payload", error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CapsView, Cost};

    #[test]
    fn today_is_an_iso_date() {
        let today = today_utc();
        assert_eq!(today.len(), 10);
        assert_eq!(&today[4..5], "-");
    }

    #[test]
    fn aggregate_spend_keeps_unknown_cost_unknown() {
        let caps = CapsView {
            available: true,
            caps: crate::model::Caps {
                per_day_usd: Some(2.0),
                ..crate::model::Caps::default()
            },
            ..CapsView::default()
        };
        let event = json!({
            "type": "budget.tick",
            "occurred_at": "2026-12-15T00:00:00.000Z",
            "payload": { "cost": { "computed_usd": 0.25, "priced_tokens": 10, "unpriced_tokens": 0, "pricing_available": true } }
        });
        let detail = RunDetail {
            run: RunSummary {
                id: "r".to_string(),
                cost: Cost::default(),
                ..RunSummary::default()
            },
            events: vec![event],
            ..RunDetail::default()
        };
        let spent = aggregate_spend(std::slice::from_ref(&detail), Some(&caps), "2026-12-15");
        assert_eq!(spent.today_usd, Some(0.25));
        assert!(!spent.today_unknown);
        assert_eq!(spent.day_cap_usd, Some(2.0));
        let unknown_event = json!({
            "type": "budget.tick",
            "occurred_at": "2026-12-15T00:00:00.000Z",
            "payload": { "cost": { "computed_usd": null, "priced_tokens": 0, "unpriced_tokens": 5, "pricing_available": false } }
        });
        let unknown = RunDetail {
            events: vec![unknown_event],
            ..RunDetail::default()
        };
        let spent = aggregate_spend(&[unknown], Some(&caps), "2026-12-15");
        assert!(spent.today_unknown);
        assert_eq!(spent.today_usd, None);
    }
}
