//! Capability-checked selection of model, effort and mode on an ACP session.
//! Every request is validated against what the engine actually advertised.

use super::caps::{ModeSurface, SessionOptions};
use super::engine::EngineId;
use super::error::CodingError;
use super::pool::wait_reply;
use super::process::Process;
use super::protocol;

#[derive(Clone, Debug, Default)]
pub struct Selection {
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: Option<String>,
}

pub fn normalize_mode(_engine: EngineId, mode: Option<&str>) -> Result<String, CodingError> {
    match mode.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok("build".to_string()),
        Some("build" | "plan") => Ok(mode.unwrap_or("build").trim().to_string()),
        Some(other) => Err(CodingError::new(
            "invalid_mode",
            format!("mode {other} is not offered; choose build or plan"),
        )),
    }
}

fn native_mode(engine: EngineId, logical: &str) -> String {
    match (engine, logical) {
        (EngineId::CommandCode, "build") => "default".to_string(),
        _ => logical.to_string(),
    }
}

fn logical_mode(engine: EngineId, native: Option<&str>) -> String {
    match (engine, native) {
        (EngineId::CommandCode, Some("plan")) => "plan".to_string(),
        (_, Some("plan")) => "plan".to_string(),
        _ => "build".to_string(),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn apply(
    process: &Process,
    engine: EngineId,
    session_id: &str,
    options: &mut SessionOptions,
    model: Option<&str>,
    effort: Option<&str>,
    mode: Option<&str>,
    timeout: std::time::Duration,
) -> Result<Selection, CodingError> {
    let requested_mode = normalize_mode(engine, mode)?;
    apply_model(process, engine, session_id, options, model, timeout)?;
    apply_effort(process, engine, session_id, options, effort, timeout)?;
    apply_mode(
        process,
        engine,
        session_id,
        options,
        &requested_mode,
        timeout,
    )?;
    let current_mode = options.current_mode.clone();
    Ok(Selection {
        model: non_empty(
            options
                .option("model")
                .map(|item| item.current_value.clone()),
        )
        .or_else(|| clean(model)),
        effort: non_empty(
            options
                .option("effort")
                .map(|item| item.current_value.clone()),
        )
        .or_else(|| clean(effort)),
        mode: Some(logical_mode(engine, current_mode.as_deref())),
    })
}

fn apply_model(
    process: &Process,
    engine: EngineId,
    session_id: &str,
    options: &mut SessionOptions,
    model: Option<&str>,
    timeout: std::time::Duration,
) -> Result<(), CodingError> {
    let Some(model) = clean(model) else {
        return Ok(());
    };
    let option = options.option("model").cloned().ok_or_else(|| {
        CodingError::new(
            "unsupported_capability",
            format!("{} does not expose model selection", engine.display_name()),
        )
    })?;
    if !option.options.is_empty() && !option.options.iter().any(|choice| choice.value == model) {
        return Err(CodingError::new(
            "unsupported_capability",
            format!("model {model} is not offered by {}", engine.display_name()),
        ));
    }
    if option.current_value != model {
        set_config(process, session_id, options, "model", &model, timeout)?;
    }
    Ok(())
}

fn apply_effort(
    process: &Process,
    engine: EngineId,
    session_id: &str,
    options: &mut SessionOptions,
    effort: Option<&str>,
    timeout: std::time::Duration,
) -> Result<(), CodingError> {
    let Some(effort) = clean(effort) else {
        return Ok(());
    };
    let option = options.option("effort").cloned().ok_or_else(|| {
        CodingError::new(
            "unsupported_capability",
            format!("{} does not expose reasoning effort", engine.display_name()),
        )
    })?;
    if !option.options.is_empty() && !option.options.iter().any(|choice| choice.value == effort) {
        return Err(CodingError::new(
            "unsupported_capability",
            format!(
                "effort {effort} is not offered by {}",
                engine.display_name()
            ),
        ));
    }
    if option.current_value != effort {
        set_config(process, session_id, options, "effort", &effort, timeout)?;
    }
    Ok(())
}

fn apply_mode(
    process: &Process,
    engine: EngineId,
    session_id: &str,
    options: &mut SessionOptions,
    logical: &str,
    timeout: std::time::Duration,
) -> Result<(), CodingError> {
    let native = native_mode(engine, logical);
    let available = options.mode_values();
    if available.is_empty() {
        if logical == "build" {
            return Ok(());
        }
        return Err(CodingError::new(
            "unsupported_capability",
            format!("{} does not expose plan mode", engine.display_name()),
        ));
    }
    if !available.iter().any(|value| value == &native) {
        return Err(CodingError::new(
            "unsupported_capability",
            format!("mode {logical} is not offered by {}", engine.display_name()),
        ));
    }
    if options.current_mode.as_deref() == Some(native.as_str()) {
        return Ok(());
    }
    match options.mode_surface {
        ModeSurface::ModesList => {
            let receiver = process.send_request(
                "session/set_mode",
                protocol::set_mode_params(session_id, &native),
            )?;
            wait_reply(receiver, timeout, "session/set_mode")?;
            options.current_mode = Some(native);
        }
        ModeSurface::ConfigOption => {
            set_config(process, session_id, options, "mode", &native, timeout)?;
        }
        ModeSurface::None => {
            if logical != "build" {
                return Err(CodingError::new(
                    "unsupported_capability",
                    "mode selection is not available",
                ));
            }
        }
    }
    Ok(())
}

fn set_config(
    process: &Process,
    session_id: &str,
    options: &mut SessionOptions,
    config_id: &str,
    value: &str,
    timeout: std::time::Duration,
) -> Result<(), CodingError> {
    let receiver = process.send_request(
        "session/set_config_option",
        protocol::set_config_params(session_id, config_id, value),
    )?;
    let result = wait_reply(
        receiver,
        timeout,
        &format!("session/set_config_option {config_id}"),
    )?;
    if !options.apply_config_options(&result) {
        return Err(CodingError::new(
            "unsupported_capability",
            format!("engine did not acknowledge config option {config_id}"),
        ));
    }
    Ok(())
}

fn clean(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}
