use std::sync::Arc;

use crate::bots::config::BotConfig;
use crate::bots::triggers::EventTrigger;
use crate::channel::ChannelState;
use crate::json::Json;
use crate::store::Store;

use super::records::{self, SCHEDULER_SESSION, SCHEDULER_SOURCE};
use super::run_bridge;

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
    index: usize,
    trigger: &'a EventTrigger,
    key: String,
    fingerprint: String,
    firing_id: String,
    event: &'a Json,
    observed: Option<Json>,
    now: &'a str,
}

impl<'a> Fired<'a> {
    fn new(
        bot: &'a BotConfig,
        index: usize,
        trigger: &'a EventTrigger,
        event: &'a Json,
        observed: Option<Json>,
        now: &'a str,
    ) -> Self {
        Self {
            bot,
            index,
            trigger,
            key: format!("{}:{}", bot.id, index),
            fingerprint: trigger.to_json().to_string(),
            firing_id: records::next_firing_id("trigger", &format!("{}-{}", bot.id, index)),
            event,
            observed,
            now,
        }
    }

    fn base(&self, status: &str) -> Vec<(&'static str, Json)> {
        let mut entries = vec![
            ("bot_id", Json::string(&self.bot.id)),
            ("trigger_key", Json::string(&self.key)),
            ("trigger_fingerprint", Json::string(&self.fingerprint)),
            ("trigger_kind", Json::string(self.trigger.kind())),
            ("trigger", self.trigger.to_json()),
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
    let fired = Fired::new(
        pending.bot,
        pending.index,
        pending.trigger,
        pending.event,
        pending.observed,
        pending.now,
    );
    if let Some(run) = run_bridge::busy_run(store, &pending.bot.id)? {
        return record_skip(
            store,
            records,
            &fired,
            "bot_busy",
            Json::string(&run.run_id),
            Json::string(run.state),
        );
    }
    if let Some(active) = state.active_run() {
        return record_skip(
            store,
            records,
            &fired,
            "run_active",
            Json::string(&active),
            Json::string("active"),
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
    let origin_ref = format!("trigger:{}:{}", fired.bot.id, fired.index);
    let run_record = Json::object(vec![
        ("bot_id", Json::string(&fired.bot.id)),
        ("trigger_key", Json::string(&fired.key)),
        ("trigger_kind", Json::string(fired.trigger.kind())),
        ("trigger", fired.trigger.to_json()),
        ("event", fired.event.clone()),
        ("fired_at", Json::string(fired.now)),
        ("firing_id", Json::string(&fired.firing_id)),
    ]);
    match run_bridge::start_bot_run(
        state,
        &fired.bot.id,
        &prompt,
        origin_ref,
        "trigger run",
        run_record,
    ) {
        Ok(run_id) => record_outcome(store, records, fired, "fired", None, None, Some(&run_id)),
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
    let status = if code == "run_active" {
        "skipped"
    } else {
        "failed"
    };
    record_outcome(
        store,
        records,
        fired,
        status,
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
        ("trigger_kind", Json::string(fired.trigger.kind())),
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
        ("trigger_kind", Json::string(fired.trigger.kind())),
        ("status", Json::string(status)),
        ("detail", Json::from(detail.map(str::to_string))),
        ("store_seq", Json::from(seq)),
    ])
}

fn trigger_prompt(bot: &BotConfig, event: &Json) -> String {
    format!("{}\n\nTriggered event:\n{}", bot.job_description, event)
}
