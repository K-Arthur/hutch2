//! Which bot config schema versions load, and what each may carry.

use crate::json::Json;
use crate::versions::{BOT_CONFIG_LEGACY_VERSIONS, BOT_CONFIG_VERSION};

/// 1.0.0 files have no origin and 1.1.0 files no delegates; both load and
/// are written back at the current version on their next save.
pub(super) fn check(value: &Json) -> Result<(), String> {
    match value.get("schema_version").and_then(Json::as_str) {
        Some(version) if version == BOT_CONFIG_VERSION => Ok(()),
        Some(version) if BOT_CONFIG_LEGACY_VERSIONS.contains(&version) => {
            let origin_too_new =
                version == BOT_CONFIG_LEGACY_VERSIONS[0] && value.get("origin").is_some();
            if origin_too_new || value.get("delegates").is_some() {
                return Err(format!("bot config {version} cannot carry that field"));
            }
            Ok(())
        }
        Some(other) => Err(format!(
            "bot config schema_version must be {BOT_CONFIG_VERSION}, got {other}"
        )),
        None => Err("bot config is missing schema_version".to_string()),
    }
}
