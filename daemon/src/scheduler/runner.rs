use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::bots::config::{BotConfig, Schedule};
use crate::channel::ChannelState;
use crate::json::Json;
use crate::store::Store;

use super::brief_runner;
use super::clock::{format_utc, parse_utc};
use super::cron::Cron;
use super::digest_runner;
use super::pause_gate;
use super::records::{self, SCHEDULER_SESSION, SCHEDULER_SOURCE};
use super::report::{event as report_event, event_with_seq as report_event_with_seq};
use super::run_bridge;
use super::timezone::Timezone;
use super::triggers;
use super::watch_runner;

const MAX_MISSED: usize = 10_000;
const TICK_INTERVAL: Duration = Duration::from_secs(1);

pub(super) struct Due {
    pub(super) latest: i64,
    pub(super) skipped: usize,
}

pub(crate) fn spawn(state: Arc<ChannelState>) -> JoinHandle<()> {
    thread::spawn(move || {
        while !state.stop.load(Ordering::SeqCst) {
            let now = crate::time::now_rfc3339();
            if let Err(error) = tick(&state, &now) {
                eprintln!("hutch scheduler: {error}");
            }
            if state.stop.load(Ordering::SeqCst) {
                break;
            }
            let delay = parse_utc(&now)
                .map(|epoch| state.studio.next_wake_delay(epoch))
                .unwrap_or(TICK_INTERVAL);
            state.studio.wait_for_change(delay);
        }
    })
}

pub(crate) fn tick(state: &Arc<ChannelState>, now: &str) -> Result<Json, String> {
    let _guard = state.scheduler_guard();
    let now_epoch = parse_utc(now)?;
    let store = state.ingest.store().clone();
    let mut records = store.scheduler_records();
    records::reconcile_attempts(&store, &mut records, now)?;
    let bots = crate::bots::config::list(&state.app_data)?;
    let mut events = Vec::new();
    for bot in &bots {
        if let Some(event) = process_schedule(state, &store, &mut records, bot, now, now_epoch)? {
            events.push(event);
        }
    }
    events.extend(triggers::poll(state, &store, &mut records, &bots, now)?);
    events.extend(watch_runner::process(state, &store, &mut records, now)?);
    if let Some(event) =
        digest_runner::process(&state.app_data, &store, &mut records, now, now_epoch)?
    {
        events.push(event);
    }
    if let Some(event) =
        brief_runner::process(&state.app_data, &store, &mut records, now, now_epoch)?
    {
        events.push(event);
    }
    if let Ok(report) = state.studio.process_due(now)
        && let Some(Json::Array(studio_events)) = report.get("events")
    {
        events.extend(studio_events.iter().cloned());
    }
    Ok(Json::object(vec![
        ("evaluated_at", Json::string(now)),
        ("events", Json::Array(events)),
    ]))
}

pub(super) fn due_occurrence(
    cron: &Cron,
    zone: &Timezone,
    cursor: i64,
    now_epoch: i64,
) -> Result<Option<Due>, String> {
    let mut cursor = cursor;
    let mut latest = None;
    let mut count = 0usize;
    while let Some(next) = cron.next_after(zone, cursor)? {
        if next > now_epoch {
            break;
        }
        cursor = next;
        latest = Some(next);
        count += 1;
        if count > MAX_MISSED {
            return Err("schedule has more than 10000 missed occurrences".to_string());
        }
    }
    Ok(latest.map(|latest| Due {
        latest,
        skipped: count - 1,
    }))
}

fn process_schedule(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    bot: &BotConfig,
    now: &str,
    now_epoch: i64,
) -> Result<Option<Json>, String> {
    let Schedule::Cron {
        expression,
        timezone,
    } = &bot.schedule
    else {
        return Ok(None);
    };
    let cron = Cron::parse(expression)?;
    let zone = Timezone::load(timezone)?;
    let fingerprint = format!("{expression}|{timezone}");
    let Some(cursor) = records::schedule_cursor(records, &bot.id, &fingerprint) else {
        arm_schedule(store, records, bot, expression, timezone, now, now_epoch)?;
        return Ok(Some(report_event("schedule", &bot.id, "armed", None)));
    };
    let Some(due) = due_occurrence(&cron, &zone, cursor, now_epoch)? else {
        return Ok(None);
    };
    let context = ScheduleContext::new(bot, expression, timezone, &fingerprint, due, zone, now);
    run_due(state, store, records, &context)
}

struct ScheduleContext<'a> {
    bot: &'a BotConfig,
    expression: &'a str,
    timezone: &'a str,
    fingerprint: &'a str,
    due: Due,
    now: &'a str,
    local: String,
    offset: i32,
    scheduled_for: String,
    firing_id: String,
}

impl<'a> ScheduleContext<'a> {
    fn new(
        bot: &'a BotConfig,
        expression: &'a str,
        timezone: &'a str,
        fingerprint: &'a str,
        due: Due,
        zone: Timezone,
        now: &'a str,
    ) -> Self {
        let local_moment = zone.local(due.latest);
        Self {
            bot,
            expression,
            timezone,
            fingerprint,
            firing_id: records::next_firing_id("schedule", &format!("{}-{}", bot.id, due.latest)),
            scheduled_for: format_utc(due.latest),
            local: local_moment.wall_clock(),
            offset: local_moment.offset_seconds,
            due,
            now,
        }
    }

    fn base(&self, status: &str) -> Vec<(&'static str, Json)> {
        vec![
            ("bot_id", Json::string(&self.bot.id)),
            (
                "schedule_key",
                Json::string(format!("schedule:{}", self.bot.id)),
            ),
            ("fingerprint", Json::string(self.fingerprint)),
            ("expression", Json::string(self.expression)),
            ("timezone", Json::string(self.timezone)),
            ("scheduled_for", Json::string(&self.scheduled_for)),
            ("scheduled_for_local", Json::string(&self.local)),
            ("utc_offset_seconds", Json::from(self.offset)),
            ("skipped_occurrences", Json::from(self.due.skipped)),
            ("firing_id", Json::string(&self.firing_id)),
            ("evaluated_at", Json::string(self.now)),
            ("status", Json::string(status)),
        ]
    }
}

fn arm_schedule(
    store: &Store,
    records: &mut Vec<Json>,
    bot: &BotConfig,
    expression: &str,
    timezone: &str,
    now: &str,
    now_epoch: i64,
) -> Result<(), String> {
    let zone = Timezone::load(timezone)?;
    let fingerprint = format!("{expression}|{timezone}");
    let raw = Json::object(vec![
        ("bot_id", Json::string(&bot.id)),
        ("schedule_key", Json::string(format!("schedule:{}", bot.id))),
        ("fingerprint", Json::string(&fingerprint)),
        ("expression", Json::string(expression)),
        ("timezone", Json::string(timezone)),
        ("armed_at", Json::string(now)),
        ("armed_at_local", Json::string(zone.local_string(now_epoch))),
        ("status", Json::string("armed")),
    ]);
    let stored = records::append(
        store,
        SCHEDULER_SESSION,
        SCHEDULER_SOURCE,
        records::SCHEDULE_ARMED,
        raw,
    )?;
    records.push(stored);
    Ok(())
}

fn run_due(
    state: &Arc<ChannelState>,
    store: &Store,
    records: &mut Vec<Json>,
    context: &ScheduleContext<'_>,
) -> Result<Option<Json>, String> {
    if let Some(reason) = pause_gate::skip_reason(&state.app_data, &context.bot.id) {
        return record_schedule_skip(store, records, context, reason, Json::Null, Json::Null);
    }
    if let Some(run) = run_bridge::busy_run(store, &context.bot.id)? {
        return record_schedule_skip(
            store,
            records,
            context,
            "bot_busy",
            Json::string(&run.run_id),
            Json::string(run.state),
        );
    }
    if let Some(active) = state.active_run() {
        return record_schedule_skip(
            store,
            records,
            context,
            "run_active",
            Json::string(&active),
            Json::string("active"),
        );
    }
    let mut attempt = context.base("starting");
    attempt.push(("attempted_at", Json::string(context.now)));
    let stored = records::append(
        store,
        SCHEDULER_SESSION,
        SCHEDULER_SOURCE,
        records::SCHEDULE_ATTEMPT,
        Json::object(attempt),
    )?;
    records.push(stored);
    let prompt = context.bot.job_description.clone();
    let origin_ref = format!("schedule:{}", context.bot.id);
    let run_record = schedule_run_record(context);
    match run_bridge::start_bot_run(
        state,
        &context.bot.id,
        &prompt,
        origin_ref,
        "schedule run",
        run_record,
    ) {
        Ok(run_id) => record_schedule_fired(store, records, context, run_id),
        Err((_, code, message)) => record_schedule_error(store, records, context, code, message),
    }
}

fn schedule_run_record(context: &ScheduleContext<'_>) -> Json {
    Json::object(vec![
        (
            "schedule",
            Json::object(vec![
                ("kind", Json::string("cron")),
                ("expression", Json::string(context.expression)),
                ("timezone", Json::string(context.timezone)),
            ]),
        ),
        ("bot_id", Json::string(&context.bot.id)),
        ("scheduled_for", Json::string(&context.scheduled_for)),
        ("scheduled_for_local", Json::string(&context.local)),
        ("utc_offset_seconds", Json::from(context.offset)),
        ("fired_at", Json::string(context.now)),
        ("skipped_occurrences", Json::from(context.due.skipped)),
    ])
}

fn record_schedule_skip(
    store: &Store,
    records: &mut Vec<Json>,
    context: &ScheduleContext<'_>,
    reason: &str,
    existing_run_id: Json,
    existing_run_state: Json,
) -> Result<Option<Json>, String> {
    let mut entries = context.base("skipped");
    entries.push(("reason", Json::string(reason)));
    entries.push(("existing_run_id", existing_run_id));
    entries.push(("existing_run_state", existing_run_state));
    let stored = records::append(
        store,
        SCHEDULER_SESSION,
        SCHEDULER_SOURCE,
        records::SCHEDULE_SKIPPED,
        Json::object(entries),
    )?;
    let seq = records::store_seq(&stored);
    records.push(stored);
    Ok(Some(report_event_with_seq(
        "schedule",
        &context.bot.id,
        "skipped",
        Some(reason),
        seq,
    )))
}

fn record_schedule_fired(
    store: &Store,
    records: &mut Vec<Json>,
    context: &ScheduleContext<'_>,
    run_id: String,
) -> Result<Option<Json>, String> {
    let mut entries = context.base("fired");
    entries.push(("run_id", Json::string(&run_id)));
    let stored = records::append(
        store,
        SCHEDULER_SESSION,
        SCHEDULER_SOURCE,
        records::SCHEDULE_FIRED,
        Json::object(entries),
    )?;
    let seq = records::store_seq(&stored);
    records.push(stored);
    Ok(Some(report_event_with_seq(
        "schedule",
        &context.bot.id,
        "fired",
        Some(&run_id),
        seq,
    )))
}

fn record_schedule_error(
    store: &Store,
    records: &mut Vec<Json>,
    context: &ScheduleContext<'_>,
    code: &'static str,
    message: String,
) -> Result<Option<Json>, String> {
    if code == "run_active" {
        return record_schedule_skip(
            store,
            records,
            context,
            code,
            Json::Null,
            Json::string("active"),
        );
    }
    let mut entries = context.base("failed");
    entries.push(("reason", Json::string(code)));
    entries.push(("detail", Json::string(&message)));
    let stored = records::append(
        store,
        SCHEDULER_SESSION,
        SCHEDULER_SOURCE,
        records::SCHEDULE_FAILED,
        Json::object(entries),
    )?;
    let seq = records::store_seq(&stored);
    records.push(stored);
    Ok(Some(report_event_with_seq(
        "schedule",
        &context.bot.id,
        "failed",
        Some(&message),
        seq,
    )))
}
