//! How many renders the media engine may run at once. The engine reads this
//! from `<app-data>/media/config.json` when it starts, so a change made here
//! applies the next time Hutch starts, and the Video editor tab says so.

use std::fs;
use std::path::Path;

use serde_json::{Map, Value};

/// Sets `max_jobs` (1 to 4) in the media config, leaving every other key as it is.
/// A config that cannot be read is an error: it is never replaced.
pub fn write_max_jobs(app_data: &Path, jobs: u8) -> Result<(), String> {
    if !(1..=4).contains(&jobs) {
        return Err(format!("media config: max_jobs must be 1..=4, not {jobs}"));
    }
    let dir = app_data.join("media");
    let path = dir.join("config.json");
    let mut config = match fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(map)) => map,
            _ => {
                return Err(format!(
                    "media config at {} is not a JSON object",
                    path.display()
                ));
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(error) => return Err(format!("media config at {}: {error}", path.display())),
    };
    config.insert("max_jobs".to_string(), Value::from(jobs));
    fs::create_dir_all(&dir).map_err(|error| format!("media config folder: {error}"))?;
    let text = serde_json::to_string_pretty(&Value::Object(config))
        .map_err(|error| format!("media config: {error}"))?;
    fs::write(&path, text).map_err(|error| format!("media config at {}: {error}", path.display()))
}

#[cfg(test)]
#[path = "media_limits_tests.rs"]
mod tests;
