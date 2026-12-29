use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::bots::config::BotConfig;
use crate::bots::triggers::EventTrigger;
use crate::channel::ChannelState;
use crate::json::Json;
use crate::provider::{HttpRequest, HttpTransport, SystemHttp};
use crate::store::Store;

use super::records::{self, SCHEDULER_SESSION, SCHEDULER_SOURCE};
use super::trigger_dispatch::{PendingEvent, dispatch};

pub(super) fn poll(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    bots: &[BotConfig],
    now: &str,
) -> Result<Vec<Json>, String> {
    let mut results = Vec::new();
    for bot in bots {
        for (index, trigger) in bot.triggers.iter().enumerate() {
            let observed = match trigger {
                EventTrigger::File { path } => match file_observed(&state.app_data, bot, path) {
                    Ok(value) => value,
                    Err(error) => {
                        results.push(poll_error(bot, index, trigger, &error, now));
                        continue;
                    }
                },
                EventTrigger::Url { url } => match url_observed(url) {
                    Ok(value) => value,
                    Err(error) => {
                        results.push(poll_error(bot, index, trigger, &error, now));
                        continue;
                    }
                },
                _ => continue,
            };
            let event = watched_event(trigger, &observed);
            if let Some(result) = watch_change(
                state, store, records, bot, index, trigger, observed, event, now,
            )? {
                results.push(result);
            }
        }
    }
    Ok(results)
}

fn poll_error(
    bot: &BotConfig,
    index: usize,
    trigger: &EventTrigger,
    error: &str,
    now: &str,
) -> Json {
    eprintln!(
        "hutch scheduler: trigger {} poll failed: {error}",
        trigger_key(bot, index)
    );
    Json::object(vec![
        ("kind", Json::string("trigger")),
        ("bot_id", Json::string(&bot.id)),
        ("trigger_key", Json::string(trigger_key(bot, index))),
        ("trigger_kind", Json::string(trigger.kind())),
        ("status", Json::string("poll_failed")),
        ("detail", Json::string(error)),
        ("evaluated_at", Json::string(now)),
    ])
}

fn watched_event(trigger: &EventTrigger, observed: &Json) -> Json {
    match trigger {
        EventTrigger::File { path } => Json::object(vec![
            ("kind", Json::string("file")),
            ("path", Json::string(path)),
            ("observed", observed.clone()),
        ]),
        EventTrigger::Url { url } => Json::object(vec![
            ("kind", Json::string("url")),
            ("url", Json::string(url)),
            ("observed", observed.clone()),
        ]),
        _ => Json::Null,
    }
}

#[allow(clippy::too_many_arguments)]
fn watch_change(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    bot: &BotConfig,
    index: usize,
    trigger: &EventTrigger,
    observed: Json,
    event: Json,
    now: &str,
) -> Result<Option<Json>, String> {
    let key = trigger_key(bot, index);
    let fingerprint = trigger_fingerprint(trigger);
    match records::trigger_observed(records, &key, &fingerprint) {
        None => {
            let raw = Json::object(vec![
                ("bot_id", Json::string(&bot.id)),
                ("trigger_key", Json::string(&key)),
                ("trigger_fingerprint", Json::string(&fingerprint)),
                ("trigger_kind", Json::string(trigger.kind())),
                ("trigger", trigger.to_json()),
                ("observed", observed),
                ("armed_at", Json::string(now)),
                ("status", Json::string("armed")),
            ]);
            let stored = records::append(
                store,
                SCHEDULER_SESSION,
                SCHEDULER_SOURCE,
                records::TRIGGER_ARMED,
                raw,
            )?;
            let seq = records::store_seq(&stored);
            records.push(stored);
            Ok(Some(report(
                &bot.id,
                &key,
                trigger.kind(),
                "armed",
                None,
                seq,
            )))
        }
        Some(last) if last == observed.to_string() => Ok(None),
        Some(_) => Ok(Some(dispatch(
            state,
            store,
            records,
            PendingEvent {
                bot,
                index,
                trigger,
                event: &event,
                observed: Some(observed),
                now,
            },
        )?)),
    }
}

pub(crate) fn email_arrived(
    state: &Arc<ChannelState>,
    sender: &str,
    subject: &str,
    message_id: &str,
    now: &str,
) -> Result<Json, String> {
    let _guard = state.scheduler_guard();
    let store = state.ingest.store().clone();
    let mut records = store.records().map_err(|error| error.to_string())?;
    let bots = crate::bots::config::list(&state.app_data)?;
    let event = Json::object(vec![
        ("kind", Json::string("email")),
        ("sender", Json::string(sender)),
        ("subject", Json::string(subject)),
        ("message_id", Json::string(message_id)),
    ]);
    let mut results = Vec::new();
    for bot in &bots {
        for (index, trigger) in bot.triggers.iter().enumerate() {
            if !email_matches(trigger, subject) {
                continue;
            }
            results.push(dispatch(
                state,
                &store,
                &mut records,
                PendingEvent {
                    bot,
                    index,
                    trigger,
                    event: &event,
                    observed: None,
                    now,
                },
            )?);
        }
    }
    Ok(Json::object(vec![
        ("kind", Json::string("email")),
        ("matched", Json::from(results.len() as u64)),
        ("results", Json::Array(results)),
    ]))
}

fn email_matches(trigger: &EventTrigger, subject: &str) -> bool {
    match trigger {
        EventTrigger::Email { subject_contains } => subject_contains
            .as_ref()
            .is_none_or(|needle| subject.contains(needle)),
        _ => false,
    }
}

/// Fires the webhook triggers on `path`. `only` limits it to the assistants
/// whose hook token the caller presented; `None` is the deprecated
/// bearer-token route, which fires every trigger on the path.
pub(crate) fn webhook_received(
    state: &Arc<ChannelState>,
    path: &str,
    body: &str,
    now: &str,
    only: Option<&[String]>,
) -> Result<Json, String> {
    let _guard = state.scheduler_guard();
    webhook_received_locked(state, path, body, now, only)
}

/// As `webhook_received`, with the caller already holding `scheduler_guard`
/// so an idempotency check and the dispatch cannot interleave.
pub(crate) fn webhook_received_locked(
    state: &Arc<ChannelState>,
    path: &str,
    body: &str,
    now: &str,
    only: Option<&[String]>,
) -> Result<Json, String> {
    let store = state.ingest.store().clone();
    let mut records = store.records().map_err(|error| error.to_string())?;
    let bots = crate::bots::config::list(&state.app_data)?;
    let event = Json::object(vec![
        ("kind", Json::string("webhook")),
        ("path", Json::string(path)),
        ("body", Json::string(body)),
    ]);
    let wanted = normalize_path(path);
    let mut results = Vec::new();
    for bot in &bots {
        if only.is_some_and(|holders| !holders.contains(&bot.id)) {
            continue;
        }
        for (index, trigger) in bot.triggers.iter().enumerate() {
            if !webhook_matches(trigger, &wanted) {
                continue;
            }
            results.push(dispatch(
                state,
                &store,
                &mut records,
                PendingEvent {
                    bot,
                    index,
                    trigger,
                    event: &event,
                    observed: None,
                    now,
                },
            )?);
        }
    }
    Ok(Json::object(vec![
        ("kind", Json::string("webhook")),
        ("path", Json::string(path)),
        ("matched", Json::from(results.len() as u64)),
        ("results", Json::Array(results)),
    ]))
}

fn webhook_matches(trigger: &EventTrigger, wanted: &str) -> bool {
    match trigger {
        EventTrigger::Webhook { path } => normalize_path(path) == wanted,
        _ => false,
    }
}

fn normalize_path(path: &str) -> String {
    if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    }
}

fn trigger_key(bot: &BotConfig, index: usize) -> String {
    format!("{}:{}", bot.id, index)
}

fn trigger_fingerprint(trigger: &EventTrigger) -> String {
    trigger.to_json().to_string()
}

fn report(
    bot_id: &str,
    key: &str,
    kind: &str,
    status: &str,
    detail: Option<&str>,
    store_seq: u64,
) -> Json {
    Json::object(vec![
        ("kind", Json::string("trigger")),
        ("bot_id", Json::string(bot_id)),
        ("trigger_key", Json::string(key)),
        ("trigger_kind", Json::string(kind)),
        ("status", Json::string(status)),
        ("detail", Json::from(detail.map(str::to_string))),
        ("store_seq", Json::from(store_seq)),
    ])
}

fn file_observed(app_data: &Path, bot: &BotConfig, path: &str) -> Result<Json, String> {
    let full = resolve_watch_path(app_data, &bot.workspace, path);
    match std::fs::metadata(&full) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Json::object(vec![
            ("exists", Json::from(false)),
            ("path", Json::string(full.to_string_lossy().as_ref())),
        ])),
        Err(error) => Err(format!(
            "cannot inspect watched file {}: {error}",
            full.display()
        )),
        Ok(metadata) => {
            let modified = metadata
                .modified()
                .ok()
                .and_then(|stamp| stamp.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_nanos() as u64)
                .unwrap_or(0);
            Ok(Json::object(vec![
                ("exists", Json::from(true)),
                ("path", Json::string(full.to_string_lossy().as_ref())),
                ("len", Json::from(metadata.len())),
                ("modified_nanos", Json::from(modified)),
            ]))
        }
    }
}

fn resolve_watch_path(app_data: &Path, workspace: &str, path: &str) -> PathBuf {
    let raw = Path::new(path);
    if raw.is_absolute() {
        return raw.to_path_buf();
    }
    let workspace_path = Path::new(workspace);
    let base = if workspace_path.is_absolute() {
        workspace_path.to_path_buf()
    } else {
        app_data.join(workspace_path)
    };
    base.join(raw)
}

fn url_observed(url: &str) -> Result<Json, String> {
    let response = SystemHttp.send(&HttpRequest {
        method: "GET".to_string(),
        url: url.to_string(),
        headers: Vec::new(),
        body: None,
    })?;
    let digest = crate::sha256::sha256_hex(response.body.as_bytes());
    Ok(Json::object(vec![
        ("status", Json::from(u64::from(response.status))),
        ("body_sha256", Json::string(digest)),
    ]))
}
