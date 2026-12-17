//! Parsing for the workspace `.hutch/checks.json` command configuration.

use std::path::Path;

use crate::json::{self, Json};

const CONFIG_PATH: &str = ".hutch/checks.json";

#[derive(Clone, Debug)]
pub(super) struct ChecksConfig {
    pub lint: Vec<Vec<String>>,
    pub test: Vec<Vec<String>>,
}

impl ChecksConfig {
    pub fn is_empty(&self) -> bool {
        self.lint.is_empty() && self.test.is_empty()
    }
}

pub(super) fn load(workspace: &Path) -> Result<Option<ChecksConfig>, String> {
    let path = workspace.join(CONFIG_PATH);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    let value = json::parse(&text).map_err(|error| format!("{CONFIG_PATH}: {error}"))?;
    let entries = value
        .as_object()
        .ok_or_else(|| format!("{CONFIG_PATH} must contain a JSON object"))?;
    let mut config = ChecksConfig {
        lint: Vec::new(),
        test: Vec::new(),
    };
    for (key, value) in entries {
        match key.as_str() {
            "lint" => config.lint = parse_commands(value, "lint")?,
            "test" => config.test = parse_commands(value, "test")?,
            other => return Err(format!("{CONFIG_PATH}: unknown field {other}")),
        }
    }
    Ok((!config.is_empty()).then_some(config))
}

fn parse_commands(value: &Json, name: &str) -> Result<Vec<Vec<String>>, String> {
    let Some(items) = value.as_array() else {
        return Err(format!("{CONFIG_PATH}: {name} must be an array"));
    };
    items
        .iter()
        .enumerate()
        .map(|(index, item)| parse_command(item, name, index))
        .collect()
}

fn parse_command(value: &Json, name: &str, index: usize) -> Result<Vec<String>, String> {
    let Some(parts) = value.as_array() else {
        return Err(format!(
            "{CONFIG_PATH}: {name}[{index}] must be an argv array"
        ));
    };
    if parts.is_empty() {
        return Err(format!("{CONFIG_PATH}: {name}[{index}] is empty"));
    }
    parts
        .iter()
        .map(|part| {
            part.as_str()
                .filter(|text| !text.is_empty())
                .map(str::to_string)
                .ok_or_else(|| {
                    format!("{CONFIG_PATH}: {name}[{index}] parts must be non-empty strings")
                })
        })
        .collect()
}
