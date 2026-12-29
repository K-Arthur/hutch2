//! Session configuration options advertised by an ACP engine during
//! `session/new` or `session/load`.

use crate::json::Json;

use super::caps::{clipped, text_field};
use super::caps_parse::{parse_config_options, parse_modes};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeSurface {
    ModesList,
    ConfigOption,
    None,
}

#[derive(Clone, Debug)]
pub struct ModeOption {
    pub id: String,
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug)]
pub struct ConfigChoice {
    pub value: String,
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug)]
pub struct ConfigOption {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub current_value: String,
    pub options: Vec<ConfigChoice>,
}

#[derive(Clone, Debug)]
pub struct SessionOptions {
    pub modes: Vec<ModeOption>,
    pub current_mode: Option<String>,
    pub mode_surface: ModeSurface,
    pub config_options: Vec<ConfigOption>,
}

impl SessionOptions {
    pub fn parse(result: &Json) -> Self {
        let modes_object = result.get("modes");
        let modes = parse_modes(modes_object);
        let config_options = parse_config_options(result.get("configOptions"));
        let config_mode = config_options.iter().find(|item| item.id == "mode");
        let (mode_surface, current_mode) = if modes_object.is_some() && !modes.is_empty() {
            (
                ModeSurface::ModesList,
                text_field(modes_object, "currentModeId"),
            )
        } else if config_mode.is_some() {
            (
                ModeSurface::ConfigOption,
                config_mode.map(|item| item.current_value.clone()),
            )
        } else {
            (ModeSurface::None, None)
        };
        Self {
            modes,
            current_mode,
            mode_surface,
            config_options,
        }
    }

    /// Rebuilds options from the normalized snapshot stored in a session record.
    pub fn from_stored(value: &Json) -> Self {
        let modes: Vec<ModeOption> = value
            .get("modes")
            .and_then(Json::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        Some(ModeOption {
                            id: text_field(Some(item), "id")?,
                            name: clipped(text_field(Some(item), "name")),
                            description: clipped(text_field(Some(item), "description")),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let config_options = parse_config_options(value.get("config_options"));
        let current_mode = text_field(Some(value), "current_mode");
        let mode_surface = if !modes.is_empty() {
            ModeSurface::ModesList
        } else if config_options.iter().any(|item| item.id == "mode") {
            ModeSurface::ConfigOption
        } else {
            ModeSurface::None
        };
        Self {
            modes,
            current_mode,
            mode_surface,
            config_options,
        }
    }

    pub fn option(&self, id: &str) -> Option<&ConfigOption> {
        self.config_options.iter().find(|item| item.id == id)
    }

    pub fn mode_values(&self) -> Vec<String> {
        if let Some(option) = self.option("mode") {
            return option
                .options
                .iter()
                .map(|item| item.value.clone())
                .collect();
        }
        self.modes.iter().map(|mode| mode.id.clone()).collect()
    }

    pub fn apply_config_options(&mut self, result: &Json) -> bool {
        let Some(options) = result.get("configOptions") else {
            return false;
        };
        self.config_options = parse_config_options(Some(options));
        if let Some(mode) = self.option("mode") {
            self.current_mode = Some(mode.current_value.clone());
        }
        true
    }

    pub fn to_json(&self) -> Json {
        let modes = if !self.modes.is_empty() {
            self.modes.clone()
        } else {
            self.option("mode")
                .map(|option| {
                    option
                        .options
                        .iter()
                        .map(|choice| ModeOption {
                            id: choice.value.clone(),
                            name: choice.name.clone(),
                            description: choice.description.clone(),
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        Json::object(vec![
            (
                "modes",
                Json::Array(
                    modes
                        .iter()
                        .map(|mode| {
                            Json::object(vec![
                                ("id", Json::string(&mode.id)),
                                ("name", Json::string(&mode.name)),
                                ("description", Json::string(&mode.description)),
                            ])
                        })
                        .collect(),
                ),
            ),
            ("current_mode", Json::from(self.current_mode.clone())),
            (
                "config_options",
                Json::Array(
                    self.config_options
                        .iter()
                        .map(ConfigOption::to_json)
                        .collect(),
                ),
            ),
        ])
    }
}

impl ConfigOption {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("id", Json::string(&self.id)),
            ("name", Json::string(&self.name)),
            ("description", Json::string(&self.description)),
            ("category", Json::string(&self.category)),
            ("current_value", Json::string(&self.current_value)),
            (
                "options",
                Json::Array(
                    self.options
                        .iter()
                        .map(|choice| {
                            Json::object(vec![
                                ("value", Json::string(&choice.value)),
                                ("name", Json::string(&choice.name)),
                                ("description", Json::string(&choice.description)),
                            ])
                        })
                        .collect(),
                ),
            ),
        ])
    }
}
