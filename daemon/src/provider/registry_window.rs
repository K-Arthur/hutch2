//! Optional off-peak window capability attached to model registry profiles.

use crate::json::Json;

/// Optional off-peak window attached to a model capability profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OffPeakWindow {
    pub timezone: String,
    pub days: Vec<String>,
    pub start: String,
    pub end: String,
}

impl OffPeakWindow {
    pub fn new(timezone: &str, days: &[&str], start: &str, end: &str) -> Result<Self, String> {
        if days.is_empty() || days.iter().any(|day| day.trim().is_empty()) {
            return Err("off_peak_window days must not be empty".to_string());
        }
        if !valid_clock(start) || !valid_clock(end) {
            return Err("off_peak_window start and end must be HH:MM".to_string());
        }
        Ok(Self {
            timezone: timezone.to_string(),
            days: days.iter().map(|day| (*day).to_string()).collect(),
            start: start.to_string(),
            end: end.to_string(),
        })
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("timezone", Json::string(&self.timezone)),
            (
                "days",
                Json::Array(self.days.iter().map(Json::string).collect()),
            ),
            ("start", Json::string(&self.start)),
            ("end", Json::string(&self.end)),
        ])
    }
}

fn valid_clock(value: &str) -> bool {
    let Some((hour, minute)) = value.split_once(':') else {
        return false;
    };
    hour.parse::<u32>().is_ok_and(|value| value <= 23)
        && minute.parse::<u32>().is_ok_and(|value| value <= 59)
}
