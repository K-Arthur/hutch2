//! Live provider catalog, media provider and search selection sections for
//! the TUI Providers screen. Values come from the daemon routes; missing
//! catalogs render an explicit unavailable line instead of invented rows.

use serde_json::Value;

use crate::app::App;
use crate::cell::{Line, Style, wrap_text};
use crate::theme::Role;
use crate::ui::t5_common::section_header;

fn push(lines: &mut Vec<Line>, role: Role, text: String, width: usize) {
    for wrapped in wrap_text(&text, width, Style::new().fg(role)) {
        lines.push(wrapped);
    }
}

fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

pub fn push_catalogs(lines: &mut Vec<Line>, app: &App, width: usize) {
    let Some(catalog) = app.providers.as_ref() else {
        return;
    };
    let catalog_value = &catalog.catalog;
    push_models(lines, catalog_value.get("model"), width);
    push_media(lines, catalog_value.get("media"), width);
    push_search(lines, catalog_value.get("websearch"), width);
}

fn push_models(lines: &mut Vec<Line>, catalog: Option<&Value>, width: usize) {
    lines.push(Line::new());
    lines.push(section_header(
        "MODEL PROVIDER CATALOG · daemon /v1/providers",
        width,
    ));
    let Some(value) = catalog.filter(|item| !item.is_null()) else {
        push(
            lines,
            Role::Secondary,
            "catalog route unavailable (daemon offline or old); key records above remain real"
                .to_string(),
            width,
        );
        return;
    };
    let rows = array(value, "providers");
    if rows.is_empty() {
        push(
            lines,
            Role::Secondary,
            "no model providers registered".to_string(),
            width,
        );
    }
    for row in rows {
        let connected = row
            .get("connected")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let status = text(row.get("status"));
        let word = if connected {
            "connected"
        } else {
            status.as_str()
        };
        push(
            lines,
            Role::Secondary,
            format!(
                "{} ({}) · {} · {word} · {} live models",
                text(row.get("name")),
                text(row.get("id")),
                text(row.get("category")),
                array(row, "models").len()
            ),
            width,
        );
    }
}

fn push_media(lines: &mut Vec<Line>, catalog: Option<&Value>, width: usize) {
    lines.push(Line::new());
    lines.push(section_header(
        "MEDIA & SPEECH PROVIDERS · daemon /v1/media/providers",
        width,
    ));
    let Some(value) = catalog.filter(|item| !item.is_null()) else {
        push(
            lines,
            Role::Secondary,
            "media provider route unavailable; no media provider state is inferred".to_string(),
            width,
        );
        return;
    };
    let rows = array(value, "providers");
    if rows.is_empty() {
        push(
            lines,
            Role::Secondary,
            "no media providers registered".to_string(),
            width,
        );
    }
    for row in rows {
        push(
            lines,
            Role::Secondary,
            format!(
                "{} ({}) · {} · {} wired / {} conditional capabilities · {}",
                text(row.get("name")),
                text(row.get("id")),
                text(row.get("connection_state")),
                array(row, "supported_capabilities").len(),
                array(row, "conditional_capabilities").len(),
                text(row.get("effective_endpoint"))
            ),
            width,
        );
    }
    if let Some(selection) = value.get("selection") {
        push(lines, Role::Secondary, selection_text(selection), width);
    }
}

fn selection_text(selection: &Value) -> String {
    let roles: Vec<String> = ["image", "video", "speech", "transcription", "music"]
        .iter()
        .map(|role| {
            let selected = text(selection.get(*role));
            let value = if selected.is_empty() {
                "none".to_string()
            } else {
                selected
            };
            format!("{role}={value}")
        })
        .collect();
    format!("selection: {}", roles.join(" · "))
}

fn push_search(lines: &mut Vec<Line>, catalog: Option<&Value>, width: usize) {
    lines.push(Line::new());
    lines.push(section_header(
        "SEARCH PROVIDER · daemon /v1/websearch",
        width,
    ));
    let Some(value) = catalog.filter(|item| !item.is_null()) else {
        push(
            lines,
            Role::Secondary,
            "search provider route unavailable; search stays at the daemon's default when reachable".to_string(),
            width,
        );
        return;
    };
    let selected = value
        .get("config")
        .map(|config| text(config.get("provider")))
        .unwrap_or_default();
    push(
        lines,
        Role::Secondary,
        format!("selected: {selected}"),
        width,
    );
    for row in array(value, "providers") {
        let key = if row
            .get("key_present")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            "key stored"
        } else {
            "no key"
        };
        push(
            lines,
            Role::Secondary,
            format!(
                "{} ({}) · {key} · third party outside Zero Data Retention routing",
                text(row.get("name")),
                text(row.get("id"))
            ),
            width,
        );
    }
}
