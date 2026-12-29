use std::sync::Arc;

use crate::bots::config::BotConfig;
use crate::bots::triggers::EventTrigger;
use crate::channel::ChannelState;
use crate::json::Json;
use crate::store::Store;
use crate::watchers::WatchWake;

use super::pause_gate;
use super::records::{self, SCHEDULER_SESSION, SCHEDULER_SOURCE};
use super::run_bridge::{self, BotStart};

pub(super) struct PendingEvent<'a> {
    pub bot: &'a BotConfig,
    pub index: usize,
    pub trigger: &'a EventTrigger,
    pub event: &'a Json,
    pub observed: Option<Json>,
    pub now: &'a str,
}

struct Fired<'a> {
    bot: &'a BotConfig,
    key: String,
    fingerprint: String,
    trigger_kind: String,
    trigger: Json,
    event: &'a Json,
    observed: Option<Json>,
    firing_id: String,
    origin_ref: String,
    now: &'a str,
}

impl<'a> Fired<'a> {
    fn from_pending(pending: PendingEvent<'a>) -> Self {
        let trigger = pending.trigger.to_json();
        Self {
            bot: pending.bot,
            key: format!("{}:{}", pending.bot.id, pending.index),
            fingerprint: trigger.to_string(),
            trigger_kind: pending.trigger.kind().to_string(),
            trigger,
            event: pending.event,
            observed: pending.observed,
            firing_id: records::next_firing_id(
                "trigger",
                &format!("{}-{}", pending.bot.id, pending.index),
            ),
            origin_ref: format!("trigger:{}:{}", pending.bot.id, pending.index),
            now: pending.now,
        }
    }

    fn from_watch(bot: &'a BotConfig, wake: &WatchWake, event: &'a Json, now: &'a str) -> Self {
        Self {
            bot,
            key: format!("watch:{}:{}", bot.id, wake.source_id),
            fingerprint: wake.source_fingerprint.clone(),
            trigger_kind: "watch".to_string(),
            trigger: Json::object(vec![
                ("kind", Json::string("watch")),
                ("watcher_id", Json::string(&wake.source_id)),
            ]),
            event,
            observed: Some(Json::object(vec![
                ("changed_count", Json::from(wake.changes.len())),
                ("changes", Json::Array(wake.changes.clone())),
            ])),
            firing_id: records::next_firing_id(
                "trigger",
                &format!("watch-{}-{}", bot.id, wake.source_id),
            ),
            origin_ref: format!("trigger:watch:{}:{}", bot.id, wake.source_id),
            now,
        }
    }

    fn base(&self, status: &str) -> Vec<(&'static str, Json)> {
        let mut entries = vec![
            ("bot_id", Json::string(&self.bot.id)),
            ("trigger_key", Json::string(&self.key)),
            ("trigger_fingerprint", Json::string(&self.fingerprint)),
            ("trigger_kind", Json::string(&self.trigger_kind)),
            ("trigger", self.trigger.clone()),
            ("event", self.event.clone()),
            ("firing_id", Json::string(&self.firing_id)),
            ("fired_at", Json::string(self.now)),
            ("status", Json::string(status)),
        ];
        if let Some(observed) = &self.observed {
            entries.push(("observed", observed.clone()));
        }
        entries
    }
}

pub(super) fn dispatch(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    pending: PendingEvent<'_>,
) -> Result<Json, String> {
    let fired = Fired::from_pending(pending);
    dispatch_fired(state, store, records, fired)
}

pub(super) fn dispatch_watch(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    bot: &BotConfig,
    wake: &WatchWake,
    now: &str,
) -> Result<Json, String> {
    let event = watch_event(wake);
    let fired = Fired::from_watch(bot, wake, &event, now);
    dispatch_fired(state, store, records, fired)
}

fn watch_event(wake: &WatchWake) -> Json {
    Json::object(vec![
        ("kind", Json::string("watch")),
        ("watcher_id", Json::string(&wake.source_id)),
        ("source_kind", Json::string(&wake.source_kind)),
        ("diff_id", Json::string(&wake.diff_id)),
        ("diff_record", Json::from(wake.diff_record)),
        ("changed_count", Json::from(wake.changes.len())),
        ("changes", Json::Array(wake.changes.clone())),
    ])
}

fn dispatch_fired(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    fired: Fired<'_>,
) -> Result<Json, String> {
    if let Some(reason) = pause_gate::skip_reason(&state.app_data, &fired.bot.id) {
        return record_skip(store, records, &fired, reason, Json::Null, Json::Null);
    }
    if let Some(turn_id) = run_bridge::waiting_turn(state, &fired.bot.id)? {
        return record_skip(
            store,
            records,
            &fired,
            "already_queued",
            Json::Null,
            Json::string(format!("queued as {turn_id}")),
        );
    }
    write_attempt(store, records, &fired)?;
    run_attempt(state, store, records, &fired)
}

fn write_attempt(store: &Store, records: &mut Vec<Json>, fired: &Fired<'_>) -> Result<(), String> {
    let stored = records::append(
        store,
        SCHEDULER_SESSION,
        SCHEDULER_SOURCE,
        records::TRIGGER_ATTEMPT,
        Json::object(fired.base("starting")),
    )?;
    records.push(stored);
    Ok(())
}

fn run_attempt(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    fired: &Fired<'_>,
) -> Result<Json, String> {
    let prompt = trigger_prompt(fired.bot, fired.event);
    let run_record = Json::object(vec![
        ("bot_id", Json::string(&fired.bot.id)),
        ("trigger_key", Json::string(&fired.key)),
        ("trigger_kind", Json::string(&fired.trigger_kind)),
        ("trigger", fired.trigger.clone()),
        ("event", fired.event.clone()),
        ("fired_at", Json::string(fired.now)),
        ("firing_id", Json::string(&fired.firing_id)),
    ]);
    match run_bridge::start_bot_run(
        state,
        &fired.bot.id,
        &prompt,
        fired.origin_ref.clone(),
        "trigger run",
        run_record,
    ) {
        Ok(BotStart::Started(run_id)) => {
            record_outcome(store, records, fired, "fired", None, None, Some(&run_id))
        }
        Ok(BotStart::Queued { turn_id, .. }) => {
            record_outcome(store, records, fired, "queued", None, Some(&turn_id), None)
        }
        Err((_, code, message)) => record_failure(store, records, fired, code, message),
    }
}

fn record_failure(
    store: &Store,
    records: &mut Vec<Json>,
    fired: &Fired<'_>,
    code: &str,
    message: String,
) -> Result<Json, String> {
    record_outcome(
        store,
        records,
        fired,
        "failed",
        Some(code),
        Some(&message),
        None,
    )
}

fn record_skip(
    store: &Store,
    records: &mut Vec<Json>,
    fired: &Fired<'_>,
    reason: &str,
    existing_run_id: Json,
    existing_run_state: Json,
) -> Result<Json, String> {
    let mut entries = fired.base("skipped");
    entries.push(("reason", Json::string(reason)));
    entries.push(("existing_run_id", existing_run_id));
    entries.push(("existing_run_state", existing_run_state));
    let stored = records::append(
        store,
        SCHEDULER_SESSION,
        SCHEDULER_SOURCE,
        records::TRIGGER_SKIPPED,
        Json::object(entries),
    )?;
    let seq = records::store_seq(&stored);
    let report = report_json(fired, "skipped", Some(reason), seq);
    records.push(stored);
    Ok(report)
}

fn record_outcome(
    store: &Store,
    records: &mut Vec<Json>,
    fired: &Fired<'_>,
    status: &str,
    reason: Option<&str>,
    detail: Option<&str>,
    run_id: Option<&str>,
) -> Result<Json, String> {
    let mut entries = vec![
        ("bot_id", Json::string(&fired.bot.id)),
        ("trigger_key", Json::string(&fired.key)),
        ("trigger_fingerprint", Json::string(&fired.fingerprint)),
        ("trigger_kind", Json::string(&fired.trigger_kind)),
        ("firing_id", Json::string(&fired.firing_id)),
        ("fired_at", Json::string(fired.now)),
        ("status", Json::string(status)),
    ];
    if let Some(reason) = reason {
        entries.push(("reason", Json::string(reason)));
    }
    if let Some(detail) = detail {
        entries.push(("detail", Json::string(detail)));
    }
    if let Some(run_id) = run_id {
        entries.push(("run_id", Json::string(run_id)));
    }
    let record_reason = match status {
        "fired" => records::TRIGGER_FIRED,
        "queued" => records::TRIGGER_QUEUED,
        "skipped" => records::TRIGGER_SKIPPED,
        _ => records::TRIGGER_FAILED,
    };
    let stored = records::append(
        store,
        SCHEDULER_SESSION,
        SCHEDULER_SOURCE,
        record_reason,
        Json::object(entries),
    )?;
    let seq = records::store_seq(&stored);
    let report = report_json(fired, status, run_id.or(reason), seq);
    records.push(stored);
    Ok(report)
}

fn report_json(fired: &Fired<'_>, status: &str, detail: Option<&str>, seq: u64) -> Json {
    Json::object(vec![
        ("kind", Json::string("trigger")),
        ("bot_id", Json::string(&fired.bot.id)),
        ("trigger_key", Json::string(&fired.key)),
        ("trigger_kind", Json::string(&fired.trigger_kind)),
        ("status", Json::string(status)),
        ("detail", Json::from(detail.map(str::to_string))),
        ("store_seq", Json::from(seq)),
    ])
}

/// The job description, then the event wrapped as outside data. The gate's
/// stated intent for these runs is the job description alone
/// (`policy/intent.rs`), so nothing in the event can widen it.
fn trigger_prompt(bot: &BotConfig, event: &Json) -> String {
    let source = event.get("kind").and_then(Json::as_str).unwrap_or("event");
    format!(
        "{}\n\nTriggered event:\n{}",
        bot.job_description,
        crate::hooks::untrusted_event(source, &event.to_string())
    )
}
