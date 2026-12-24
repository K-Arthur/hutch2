//! Non-blocking screen-reader detection for the `Settings → Appearance →
//! Screen reader` choice (`auto`, `on`, `off`).
//!
//! `on` and `off` are explicit and never probe the OS. `auto` checks the
//! `HUTCH_SCREEN_READER` override first, then a short-lived in-memory cache,
//! then the best-effort platform probe. Every probe fails closed to Off and is
//! invoked only from the async Tauri command after the first frame, so cold
//! start never spawns a process or waits on D-Bus.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tauri::State;

use crate::AppState;

mod probe;
#[cfg(test)]
mod tests;

const CACHE_TTL: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detection {
    pub choice: String,
    pub available: bool,
    pub enabled: bool,
    pub source: String,
    pub checked_at: String,
    pub error: Option<String>,
}

impl Detection {
    pub fn to_json(&self) -> Value {
        json!({
            "choice": self.choice,
            "available": self.available,
            "enabled": self.enabled,
            "source": self.source,
            "checked_at": self.checked_at,
            "error": self.error,
        })
    }
}

struct Cached {
    detection: Detection,
    stored_at: SystemTime,
}

static CACHE: Mutex<Option<Cached>> = Mutex::new(None);

/// Normalize a stored or supplied choice; unknown values fall back to `auto`.
pub fn normalize_choice(raw: Option<&str>) -> &'static str {
    match raw.unwrap_or("").trim() {
        "on" => "on",
        "off" => "off",
        "auto" => "auto",
        _ => "auto",
    }
}

/// Resolve the effective screen-reader state for `choice`. `Auto` uses an
/// explicit environment override, then a 5-minute cache, then a best-effort
/// platform probe. Failures always yield `available: false, enabled: false`.
pub fn detect(app_data: &Path, raw_choice: Option<&str>) -> Result<Detection, String> {
    let choice = match raw_choice.filter(|value| !value.trim().is_empty()) {
        Some(value) => normalize_choice(Some(value)),
        None => {
            let stored = crate::preferences::load_preferences(app_data)
                .map(|prefs| prefs.appearance.screen_reader)
                .unwrap_or_else(|_| "auto".to_string());
            normalize_choice(Some(&stored))
        }
    };
    if choice == "on" || choice == "off" {
        return Ok(Detection {
            choice: choice.to_string(),
            available: true,
            enabled: choice == "on",
            source: "none".to_string(),
            checked_at: utc_stamp(),
            error: None,
        });
    }
    if let Some(enabled) = probe::env_override() {
        return Ok(Detection {
            choice: "auto".to_string(),
            available: true,
            enabled,
            source: "env".to_string(),
            checked_at: utc_stamp(),
            error: None,
        });
    }
    if let Some(cached) = cached_detection() {
        return Ok(cached);
    }
    let result = probe::run_probe();
    let detection = Detection {
        choice: "auto".to_string(),
        available: result.available,
        enabled: result.enabled,
        source: result.source.to_string(),
        checked_at: utc_stamp(),
        error: result.error,
    };
    store_cache(&detection);
    Ok(detection)
}

fn cached_detection() -> Option<Detection> {
    let guard = CACHE.lock().ok()?;
    let cached = guard.as_ref()?;
    let fresh = cached
        .stored_at
        .elapsed()
        .map(|elapsed| elapsed < CACHE_TTL)
        .unwrap_or(false);
    fresh.then(|| cached.detection.clone())
}

fn store_cache(detection: &Detection) {
    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some(Cached {
            detection: detection.clone(),
            stored_at: SystemTime::now(),
        });
    }
}

#[cfg(test)]
fn clear_cache() {
    if let Ok(mut guard) = CACHE.lock() {
        *guard = None;
    }
}

#[tauri::command(async)]
pub fn screen_reader_detect(
    choice: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let app_data = state.app_data.clone();
    let raw = choice;
    let detection = std::thread::spawn(move || detect(&app_data, raw.as_deref()))
        .join()
        .map_err(|_| "screen-reader detection worker panicked".to_string())??;
    Ok(detection.to_json())
}

/// UTC RFC 3339 timestamp without adding a time dependency.
fn utc_stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        (rem % 3_600) / 60,
        rem % 60
    )
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}
