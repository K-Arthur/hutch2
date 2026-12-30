mod brief_runner;
mod clock;
pub mod cron;
mod digest;
mod digest_run;
mod digest_runner;
pub(crate) mod hook_deliveries;
mod pause_gate;
mod posix;
mod records;
mod report;
mod routine_actions;
mod routine_agent;
mod routine_agent_start;
mod routine_deliveries;
mod routine_history;
mod routine_notify;
mod routine_records;
mod routine_recovery;
mod routine_runner;
mod routine_settle;
mod routine_steps;
mod run_bridge;
mod runner;
mod schedule_outcome;
mod timezone;
mod trigger_dispatch;
mod triggers;
mod watch_runner;
mod webhook_dispatch;

use crate::json::Json;
use crate::store::Store;

pub(crate) use clock::{civil_from_days, days_from_civil};
pub use clock::{format_utc, parse_utc};
pub use cron::Cron;
pub use timezone::{LocalMoment, Timezone};

pub(crate) use routine_deliveries::list as routine_deliveries;
pub(crate) use routine_history::{assistant_firings, firings as routine_firings};
pub(crate) use routine_runner::{
    record_change as record_routine_change, run_now as run_routine_now,
};
pub(crate) use runner::{spawn, tick};
pub(crate) use triggers::{email_arrived, webhook_received, webhook_received_locked};

pub(crate) fn latest_digest(store: &Store) -> Result<Option<Json>, String> {
    digest::latest(store)
}

pub(crate) fn latest_brief(store: &Store) -> Result<Option<Json>, String> {
    brief_runner::latest(store)
}
