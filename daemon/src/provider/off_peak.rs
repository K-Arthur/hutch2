//! Off-peak scheduling policy for batch/background Routines. Interactive runs
//! and non-eligible tasks never defer; deferred work never exceeds
//! `max_defer_seconds`, and DST gaps/overlaps resolve through local wall-clock
//! checks instead of marking a job stuck.

use crate::json::Json;

mod parse;
mod zone;
use parse::{format_minutes, parse_applies_to, parse_windows};
use zone::Zone;

pub const DEFAULT_MAX_DEFER_SECONDS: u64 = 28_800;
const MAX_DEFER_CEILING_SECONDS: u64 = 7 * 86_400;
const NEXT_WINDOW_SEARCH_SECONDS: i64 = 8 * 86_400;
const WEEKDAYS: &[&str] = &["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OffPeakWindow {
    pub days: Vec<u32>,
    pub start: u32,
    pub end: u32,
}

impl OffPeakWindow {
    fn contains(&self, weekday: u32, minute: u32) -> bool {
        if self.start == self.end {
            return self.days.contains(&weekday);
        }
        if self.start < self.end {
            return self.days.contains(&weekday) && minute >= self.start && minute < self.end;
        }
        let previous = (weekday + 6) % 7;
        (self.days.contains(&weekday) && minute >= self.start)
            || (self.days.contains(&previous) && minute < self.end)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OffPeakPolicy {
    pub enabled: bool,
    pub timezone: String,
    pub windows: Vec<OffPeakWindow>,
    pub applies_to: Vec<String>,
    pub max_defer_seconds: u64,
}

impl Default for OffPeakPolicy {
    fn default() -> Self {
        Self {
            enabled: false,
            timezone: "UTC".to_string(),
            windows: Vec::new(),
            applies_to: vec!["background_routine".to_string()],
            max_defer_seconds: DEFAULT_MAX_DEFER_SECONDS,
        }
    }
}

impl OffPeakPolicy {
    pub fn parse(value: Option<&Json>) -> Result<Self, String> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        if matches!(value, Json::Null) {
            return Ok(Self::default());
        }
        let entries = value
            .as_object()
            .ok_or_else(|| "router config: off_peak must be an object".to_string())?;
        for (key, _) in entries {
            if !matches!(
                key.as_str(),
                "enabled" | "timezone" | "windows" | "applies_to" | "max_defer_seconds"
            ) {
                return Err(format!("router config: off_peak has unknown field {key}"));
            }
        }
        let enabled = match value.get("enabled") {
            None => true,
            Some(Json::Bool(flag)) => *flag,
            Some(_) => return Err("router config: off_peak.enabled must be a boolean".to_string()),
        };
        let timezone = match value.get("timezone") {
            None | Some(Json::Null) => "UTC".to_string(),
            Some(Json::String(text)) => {
                Zone::parse(text)?;
                text.clone()
            }
            Some(_) => return Err("router config: off_peak.timezone must be a string".to_string()),
        };
        let windows = parse_windows(value.get("windows"))?;
        let applies_to = parse_applies_to(value.get("applies_to"))?;
        let max_defer_seconds = match value.get("max_defer_seconds") {
            None | Some(Json::Null) => DEFAULT_MAX_DEFER_SECONDS,
            Some(item) => item.as_u64().ok_or_else(|| {
                "router config: off_peak.max_defer_seconds must be a non-negative integer"
                    .to_string()
            })?,
        };
        if max_defer_seconds > MAX_DEFER_CEILING_SECONDS {
            return Err(format!(
                "router config: off_peak.max_defer_seconds must be at most {MAX_DEFER_CEILING_SECONDS}"
            ));
        }
        Ok(Self {
            enabled,
            timezone,
            windows,
            applies_to,
            max_defer_seconds,
        })
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("enabled", Json::from(self.enabled)),
            ("timezone", Json::string(&self.timezone)),
            (
                "windows",
                Json::Array(
                    self.windows
                        .iter()
                        .map(|window| {
                            Json::object(vec![
                                (
                                    "days",
                                    Json::Array(
                                        window
                                            .days
                                            .iter()
                                            .filter_map(|day| WEEKDAYS.get(*day as usize))
                                            .map(|name| Json::string(*name))
                                            .collect(),
                                    ),
                                ),
                                ("start", Json::string(format_minutes(window.start))),
                                ("end", Json::string(format_minutes(window.end))),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "applies_to",
                Json::Array(self.applies_to.iter().map(Json::string).collect()),
            ),
            ("max_defer_seconds", Json::from(self.max_defer_seconds)),
        ])
    }

    /// Evaluate whether a request with this task class should run now or wait
    /// for an off-peak window. Only `prefer_off_peak` eligible tasks defer.
    pub fn evaluate(
        &self,
        now_epoch: i64,
        task: &str,
        prefer_off_peak: bool,
    ) -> Result<OffPeakDecision, String> {
        if !self.enabled || !prefer_off_peak || !self.applies_to.iter().any(|item| item == task) {
            return Ok(OffPeakDecision::RunNow);
        }
        if self.windows.is_empty() {
            return Ok(OffPeakDecision::Skipped {
                reason: "off_peak_no_windows".to_string(),
                window_index: None,
                next_window: None,
                seconds: 0,
            });
        }
        let zone = Zone::parse(&self.timezone)?;
        if self.active_window(&zone, now_epoch).is_some() {
            return Ok(OffPeakDecision::RunNow);
        }
        let horizon = i64::try_from(self.max_defer_seconds).unwrap_or(i64::MAX);
        if let Some((probe, index)) = self.next_start(&zone, now_epoch, horizon) {
            return Ok(OffPeakDecision::Deferred {
                until: crate::scheduler::format_utc(probe),
                seconds: (probe - now_epoch).max(0) as u64,
                window_index: index,
            });
        }
        let next = self.next_start(&zone, now_epoch, NEXT_WINDOW_SEARCH_SECONDS);
        Ok(OffPeakDecision::Skipped {
            reason: "off_peak_skipped: next off-peak window exceeds max_defer_seconds".to_string(),
            window_index: next.as_ref().map(|(_, index)| *index),
            next_window: next.map(|(probe, _)| crate::scheduler::format_utc(probe)),
            seconds: self.max_defer_seconds,
        })
    }

    fn active_window(&self, zone: &Zone, epoch: i64) -> Option<usize> {
        let local = zone.local(epoch);
        let minute = local.hour * 60 + local.minute;
        self.windows
            .iter()
            .position(|window| window.contains(local.weekday, minute))
    }

    fn next_start(&self, zone: &Zone, now: i64, horizon: i64) -> Option<(i64, usize)> {
        let deadline = now.saturating_add(horizon.max(0));
        let mut probe = now - now.rem_euclid(60) + 60;
        while probe <= deadline {
            if let Some(index) = self.active_window(zone, probe) {
                return Some((probe, index));
            }
            probe = probe.saturating_add(60);
        }
        None
    }
}

pub use parse::OffPeakDecision;

#[cfg(test)]
#[path = "off_peak_tests.rs"]
mod tests;
