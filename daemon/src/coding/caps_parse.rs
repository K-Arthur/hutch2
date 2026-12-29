//! Parsing of modes and config options advertised by an ACP engine.

use crate::json::Json;

use super::caps::{clipped, text_field};
use super::caps_options::{ConfigChoice, ConfigOption, ModeOption};

const MAX_OPTIONS: usize = 600;

pub(super) fn parse_modes(value: Option<&Json>) -> Vec<ModeOption> {
    value
        .and_then(|modes| modes.get("availableModes"))
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(ModeOption {
                        id: text_field(Some(item), "id")?,
                        name: text_field(Some(item), "name").unwrap_or_default(),
                        description: clipped(text_field(Some(item), "description")),
                    })
                })
                .take(MAX_OPTIONS)
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn parse_config_options(value: Option<&Json>) -> Vec<ConfigOption> {
    value
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(parse_config_option)
                .take(MAX_OPTIONS)
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn parse_config_option(value: &Json) -> Option<ConfigOption> {
    let id = text_field(Some(value), "id")?;
    let options = value
        .get("options")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(ConfigChoice {
                        value: text_field(Some(item), "value")?,
                        name: clipped(text_field(Some(item), "name")),
                        description: clipped(text_field(Some(item), "description")),
                    })
                })
                .take(MAX_OPTIONS)
                .collect()
        })
        .unwrap_or_default();
    Some(ConfigOption {
        id,
        name: clipped(text_field(Some(value), "name")),
        description: clipped(text_field(Some(value), "description")),
        category: clipped(text_field(Some(value), "category")),
        current_value: text_field(Some(value), "currentValue")
            .or_else(|| text_field(Some(value), "current_value"))
            .unwrap_or_default(),
        options,
    })
}
