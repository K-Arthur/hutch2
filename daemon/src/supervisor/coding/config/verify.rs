use std::path::Path;

use crate::json::{self, Json};
use crate::supervisor::coding::CodingError;

use super::render::file_hash;

const REQUIRED_PERMISSIONS: [&str; 5] = [
    "edit",
    "bash",
    "webfetch",
    "external_directory",
    "doom_loop",
];

pub fn launch_args() -> [&'static str; 1] {
    ["acp"]
}

pub fn verify_effective(path: &Path) -> Result<String, CodingError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        CodingError::new(
            "config_missing",
            format!(
                "effective OpenCode config {} is missing or unreadable: {error}; failing closed",
                path.display()
            ),
        )
    })?;
    let value = json::parse(&text).map_err(|error| {
        CodingError::new(
            "config_invalid",
            format!("effective OpenCode config is malformed: {error}"),
        )
    })?;
    verify_json(&value)?;
    file_hash(path)
}

pub fn verify_json(value: &Json) -> Result<(), CodingError> {
    let permission = value.get("permission").ok_or_else(|| {
        CodingError::new(
            "config_missing",
            "effective OpenCode config has no permission block; refusing the auto-approving default",
        )
    })?;
    let entries = permission.as_object().ok_or_else(|| {
        CodingError::new(
            "config_invalid",
            "effective OpenCode config permission must be an object",
        )
    })?;
    for name in REQUIRED_PERMISSIONS {
        match permission.get(name).and_then(Json::as_str) {
            Some("ask") => {}
            Some(other) => {
                return Err(CodingError::new(
                    "config_not_asking",
                    format!("OpenCode permission.{name} is {other}, not ask; failing closed"),
                ));
            }
            None => {
                return Err(CodingError::new(
                    "config_missing",
                    format!("OpenCode permission.{name} is missing; failing closed"),
                ));
            }
        }
    }
    for (name, value) in entries {
        if !REQUIRED_PERMISSIONS.contains(&name.as_str()) {
            match value.as_str() {
                Some("ask") => {}
                _ => {
                    return Err(CodingError::new(
                        "config_not_asking",
                        format!("OpenCode permission.{name} is not ask; failing closed"),
                    ));
                }
            }
        }
    }
    let model = value.get("model").and_then(Json::as_str).unwrap_or("");
    if model.trim().is_empty() {
        return Err(CodingError::new(
            "config_invalid",
            "effective OpenCode config has no model",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_config_fails_closed_and_never_auto_approves() {
        let path =
            std::env::temp_dir().join(format!("hutch-coding-missing-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let error = verify_effective(&path).expect_err("missing config must fail closed");
        assert_eq!(error.code, "config_missing");
        assert_eq!(launch_args(), ["acp"]);
        assert!(!launch_args().contains(&"--auto"));
    }

    #[test]
    fn an_auto_approving_permission_block_is_rejected() {
        let missing = json::parse(r#"{"model":"openrouter/m","provider":{}}"#).expect("json");
        let error = verify_json(&missing).expect_err("missing permissions must fail closed");
        assert_eq!(error.code, "config_missing");
        let permissive = json::parse(
            r#"{"model":"openrouter/m","permission":{"edit":"allow","bash":"ask","webfetch":"ask","external_directory":"ask","doom_loop":"ask"}}"#,
        )
        .expect("json");
        let error = verify_json(&permissive).expect_err("auto approval must fail closed");
        assert_eq!(error.code, "config_not_asking");
    }
}
