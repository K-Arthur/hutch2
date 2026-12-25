//! Off-peak window parsing helpers and decision records.

use crate::json::Json;

use super::{OffPeakWindow, WEEKDAYS};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OffPeakDecision {
    RunNow,
    Deferred {
        until: String,
        seconds: u64,
        window_index: usize,
    },
    Skipped {
        reason: String,
        window_index: Option<usize>,
        next_window: Option<String>,
        seconds: u64,
    },
}

impl OffPeakDecision {
    pub fn to_json(&self) -> Json {
        match self {
            Self::RunNow => Json::object(vec![("decision", Json::string("run_now"))]),
            Self::Deferred {
                until,
                seconds,
                window_index,
            } => Json::object(vec![
                ("decision", Json::string("deferred_off_peak")),
                ("until", Json::string(until)),
                ("seconds", Json::from(*seconds)),
                ("window_index", Json::from(*window_index as u64)),
            ]),
            Self::Skipped {
                reason,
                window_index,
                next_window,
                seconds,
            } => Json::object(vec![
                ("decision", Json::string("off_peak_skipped")),
                ("reason", Json::string(reason)),
                ("window_index", Json::from(window_index.map(|v| v as u64))),
                ("next_window", Json::from(next_window.clone())),
                ("seconds", Json::from(*seconds)),
            ]),
        }
    }
}

pub(super) fn parse_windows(value: Option<&Json>) -> Result<Vec<OffPeakWindow>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let items = value
        .as_array()
        .ok_or_else(|| "router config: off_peak.windows must be an array".to_string())?;
    items
        .iter()
        .enumerate()
        .map(|(i, item)| parse_window(item, i))
        .collect()
}

pub(super) fn parse_window(value: &Json, index: usize) -> Result<OffPeakWindow, String> {
    let context = format!("router config: off_peak.windows[{index}]");
    let entries = value
        .as_object()
        .ok_or_else(|| format!("{context} must be an object"))?;
    for (key, _) in entries {
        if !matches!(key.as_str(), "days" | "start" | "end") {
            return Err(format!("{context} has unknown field {key}"));
        }
    }
    let days = match value.get("days") {
        Some(Json::Array(items)) if !items.is_empty() => {
            let mut days = Vec::new();
            for item in items {
                let name = item
                    .as_str()
                    .ok_or_else(|| format!("{context}.days items must be strings"))?
                    .to_ascii_lowercase();
                let day = WEEKDAYS
                    .iter()
                    .position(|value| *value == name)
                    .ok_or_else(|| format!("{context}.days has unknown day {name}"))?;
                if !days.contains(&(day as u32)) {
                    days.push(day as u32);
                }
            }
            days
        }
        _ => {
            return Err(format!(
                "{context}.days must be a non-empty array of weekdays"
            ));
        }
    };
    let start = parse_clock(value.get("start"), &context, "start")?;
    let end = parse_clock(value.get("end"), &context, "end")?;
    Ok(OffPeakWindow { days, start, end })
}

pub(super) fn parse_applies_to(value: Option<&Json>) -> Result<Vec<String>, String> {
    let Some(value) = value else {
        return Ok(vec![
            "background_routine".to_string(),
            "batch_background".to_string(),
        ]);
    };
    let items = value
        .as_array()
        .ok_or_else(|| "router config: off_peak.applies_to must be an array".to_string())?;
    let mut out = Vec::new();
    for item in items {
        let text = item
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| {
                "router config: off_peak.applies_to items must be non-empty strings".to_string()
            })?;
        if !out.iter().any(|seen| seen == text) {
            out.push(text.to_string());
        }
    }
    Ok(out)
}

pub(super) fn parse_clock(value: Option<&Json>, context: &str, name: &str) -> Result<u32, String> {
    let text = value
        .and_then(Json::as_str)
        .ok_or_else(|| format!("{context}.{name} must be HH:MM"))?;
    let Some((hour, minute)) = text.split_once(':') else {
        return Err(format!("{context}.{name} must be HH:MM"));
    };
    let hour: u32 = hour
        .parse()
        .map_err(|_| format!("{context}.{name} must be HH:MM"))?;
    let minute: u32 = minute
        .parse()
        .map_err(|_| format!("{context}.{name} must be HH:MM"))?;
    if hour > 23 || minute > 59 {
        return Err(format!("{context}.{name} is out of range"));
    }
    Ok(hour * 60 + minute)
}

pub(super) fn format_minutes(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}
