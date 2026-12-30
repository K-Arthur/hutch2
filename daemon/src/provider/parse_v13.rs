//! Parsing helpers for C4 v1.3 model identity and route capability fields.

use crate::json::Json;

use super::model::ModelRouteCapability;
use super::parse_json::{optional_str, optional_string_array};

pub(super) fn parse_identity(value: &Json) -> Result<(Option<String>, Vec<String>), String> {
    let canonical_id = optional_str(value, "canonical_id", "model")?
        .filter(|text| !text.is_empty())
        .map(str::to_string);
    let aliases = optional_string_array(value, "aliases", "model")?;
    Ok((canonical_id, aliases))
}

pub(super) fn parse_route_capabilities(value: &Json) -> Result<Vec<ModelRouteCapability>, String> {
    let Some(field) = value.get("route_capabilities") else {
        return Ok(Vec::new());
    };
    if matches!(field, Json::Null) {
        return Ok(Vec::new());
    }
    let items = field
        .as_array()
        .ok_or_else(|| "model: route_capabilities must be an array".to_string())?;
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            ModelRouteCapability::from_json(item, &format!("model.route_capabilities[{index}]"))
        })
        .collect()
}
