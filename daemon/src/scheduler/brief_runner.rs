use std::path::Path;

use crate::brief::{self, BriefWindow};
use crate::json::{self, Json};
use crate::store::Store;

use super::clock::format_utc;
use super::cron::Cron;
use super::records::{self, SCHEDULER_SESSION, SCHEDULER_SOURCE};
use super::report;
use super::runner::due_occurrence;
use super::timezone::Timezone;

const BRIEF_EXPRESSION: &str = "0 7 * * *";
const BRIEF_TIMEZONE: &str = "America/Vancouver";

struct BriefSchedule {
    expression: String,
    timezone: String,
}

impl BriefSchedule {
    fn load(app_data: &Path) -> Result<Self, String> {
        let path = app_data.join("scheduler").join("brief.json");
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self {
                    expression: BRIEF_EXPRESSION.to_string(),
                    timezone: BRIEF_TIMEZONE.to_string(),
                });
            }
            Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
        };
        let value =
            json::parse(&text).map_err(|error| format!("invalid {}: {error}", path.display()))?;
        let expression = value
            .get("expression")
            .and_then(Json::as_str)
            .ok_or_else(|| "brief schedule expression is required".to_string())?
            .to_string();
        let timezone = value
            .get("timezone")
            .and_then(Json::as_str)
            .ok_or_else(|| "brief schedule timezone is required".to_string())?
            .to_string();
        Ok(Self {
            expression,
            timezone,
        })
    }

    fn fingerprint(&self) -> String {
        format!("{}|{}", self.expression, self.timezone)
    }
}

pub(super) fn process(
    app_data: &Path,
    store: &Store,
    records: &mut Vec<Json>,
    now: &str,
    now_epoch: i64,
) -> Result<Option<Json>, String> {
    let schedule = BriefSchedule::load(app_data)?;
    let cron = Cron::parse(&schedule.expression)?;
    let zone = Timezone::load(&schedule.timezone)?;
    let Some(cursor) = records::brief_cursor(records) else {
        return arm_brief(store, records, &schedule, &zone, now, now_epoch).map(Some);
    };
    let Some(due) = due_occurrence(&cron, &zone, cursor, now_epoch)? else {
        return Ok(None);
    };
    let scheduled_for = format_utc(due.latest);
    let window = BriefWindow {
        scheduled_for: scheduled_for.clone(),
        scheduled_for_local: zone.local_string(due.latest),
        timezone: schedule.timezone.clone(),
        prepared_at: now.to_string(),
        skipped_occurrences: due.skipped,
        start_epoch: due.latest - 86_400,
        end_epoch: due.latest,
    };
    let all = store.records().map_err(|error| error.to_string())?;
    let built = brief::build(&all, &window)?;
    let stored = records::append(
        store,
        records::BRIEF_SESSION,
        records::BRIEF_SOURCE,
        records::BRIEF_PRODUCED,
        built,
    )?;
    let seq = records::store_seq(&stored);
    records.push(stored);
    Ok(Some(report::event_with_seq(
        "brief",
        "morning-brief",
        "produced",
        Some(&scheduled_for),
        seq,
    )))
}

fn arm_brief(
    store: &Store,
    records: &mut Vec<Json>,
    schedule: &BriefSchedule,
    zone: &Timezone,
    now: &str,
    now_epoch: i64,
) -> Result<Json, String> {
    let raw = Json::object(vec![
        ("fingerprint", Json::string(schedule.fingerprint())),
        ("expression", Json::string(&schedule.expression)),
        ("timezone", Json::string(&schedule.timezone)),
        ("armed_at", Json::string(now)),
        ("armed_at_local", Json::string(zone.local_string(now_epoch))),
        ("status", Json::string("armed")),
    ]);
    let stored = records::append(
        store,
        SCHEDULER_SESSION,
        SCHEDULER_SOURCE,
        records::BRIEF_ARMED,
        raw,
    )?;
    records.push(stored);
    Ok(report::event("brief", "morning-brief", "armed", None))
}

pub(super) fn latest(store: &Store) -> Result<Option<Json>, String> {
    let records = store.records().map_err(|error| error.to_string())?;
    Ok(records::brief_records(&records)
        .last()
        .and_then(|record| records::raw(record).cloned()))
}
