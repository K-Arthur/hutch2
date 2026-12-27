mod brief_runner;
mod clock;
pub mod cron;
mod digest;
mod digest_run;
mod digest_runner;
mod pause_gate;
mod posix;
mod records;
mod report;
mod run_bridge;
mod runner;
mod schedule_outcome;
mod timezone;
mod trigger_dispatch;
mod triggers;
mod watch_runner;

use crate::json::Json;
use crate::store::Store;

pub(crate) use clock::{civil_from_days, days_from_civil};
pub use clock::{format_utc, parse_utc};
pub use cron::Cron;
pub use timezone::{LocalMoment, Timezone};

pub(crate) use runner::{spawn, tick};
pub(crate) use triggers::{email_arrived, webhook_received};

pub(crate) fn latest_digest(store: &Store) -> Result<Option<Json>, String> {
    digest::latest(store)
}

pub(crate) fn latest_brief(store: &Store) -> Result<Option<Json>, String> {
    brief_runner::latest(store)
}
