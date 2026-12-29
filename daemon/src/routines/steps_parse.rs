//! Parsing and serialising routine steps: asking an agent, waiting, a typed
//! deterministic page-change condition, and notifying the routine's targets.
//! Conditions are fixed predicates, never scripts or expressions.

use crate::json::Json;

use super::model::{FieldError, MAX_INSTRUCTION};

pub const MAX_STEPS: usize = 16;
pub const MAX_WAIT_SECONDS: u32 = 7 * 24 * 3_600;
pub const MAX_NOTIFY_TEXT: usize = 4_000;
pub const MAX_URL: usize = 2_048;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    AgentTurn { instruction: String },
    Wait { seconds: u32 },
    Notify { text: Option<String> },
    Condition { url: String },
}

impl Step {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::AgentTurn { .. } => "agent_turn",
            Self::Wait { .. } => "wait",
            Self::Notify { .. } => "notify",
            Self::Condition { .. } => "condition",
        }
    }

    /// A short sentence for run history, never the full instruction.
    pub fn label(&self) -> String {
        match self {
            Self::AgentTurn { .. } => "Ask".to_string(),
            Self::Wait { seconds } => wait_label(*seconds),
            Self::Notify { .. } => "Notify".to_string(),
            Self::Condition { .. } => "Only if the page text changed".to_string(),
        }
    }
}

pub fn wait_label(seconds: u32) -> String {
    if seconds.is_multiple_of(3_600) {
        plural(seconds / 3_600, "hour")
    } else if seconds.is_multiple_of(60) {
        plural(seconds / 60, "minute")
    } else {
        plural(seconds, "second")
    }
}

fn plural(count: u32, unit: &str) -> String {
    if count == 1 {
        format!("Wait 1 {unit}")
    } else {
        format!("Wait {count} {unit}s")
    }
}

pub fn parse_steps(value: Option<&Json>) -> Result<Vec<Step>, FieldError> {
    let items = value
        .and_then(Json::as_array)
        .ok_or_else(|| FieldError::invalid("steps", "steps must be a list"))?;
    if items.is_empty() || items.len() > MAX_STEPS {
        return Err(FieldError::new(
            "steps_not_supported",
            "steps",
            format!("a routine needs 1 to {MAX_STEPS} steps"),
        ));
    }
    let mut steps = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let step = parse_step(item, index, steps.as_slice())?;
        steps.push(step);
    }
    Ok(steps)
}

fn parse_step(item: &Json, index: usize, earlier: &[Step]) -> Result<Step, FieldError> {
    let Some(object) = item.as_object() else {
        return Err(FieldError::new(
            "steps_not_supported",
            "steps",
            format!("steps[{index}] must be an object"),
        ));
    };
    let kind = item.get("kind").and_then(Json::as_str).unwrap_or("");
    match kind {
        "agent_turn" => parse_agent_turn(item, object, index),
        "wait" => parse_wait(item, object, index),
        "notify" => parse_notify(item, object, index, earlier),
        "condition" => parse_condition(item, object, index),
        other => Err(FieldError::new(
            "steps_not_supported",
            &format!("steps[{index}].kind"),
            format!(
                "step kind {other:?} is not supported; use agent_turn, wait, notify or condition"
            ),
        )),
    }
}

fn only_step_fields(
    object: &[(String, Json)],
    allowed: &[&str],
    index: usize,
) -> Result<(), FieldError> {
    if let Some((key, _)) = object
        .iter()
        .find(|(key, _)| !allowed.contains(&key.as_str()))
    {
        return Err(FieldError::new(
            "field_not_supported",
            &format!("steps[{index}].{key}"),
            format!("{key} is not a step field"),
        ));
    }
    Ok(())
}

fn parse_agent_turn(
    item: &Json,
    object: &[(String, Json)],
    index: usize,
) -> Result<Step, FieldError> {
    only_step_fields(object, &["kind", "instruction"], index)?;
    let instruction =
        super::model::bounded_text(item, "instruction", MAX_INSTRUCTION).map_err(|error| {
            FieldError::invalid(&format!("steps[{index}].instruction"), error.message)
        })?;
    Ok(Step::AgentTurn { instruction })
}

fn parse_wait(item: &Json, object: &[(String, Json)], index: usize) -> Result<Step, FieldError> {
    only_step_fields(object, &["kind", "seconds"], index)?;
    let seconds = item
        .get("seconds")
        .and_then(Json::as_u32)
        .filter(|seconds| (1..=MAX_WAIT_SECONDS).contains(seconds))
        .ok_or_else(|| {
            FieldError::invalid(
                &format!("steps[{index}].seconds"),
                format!("wait seconds must be a whole number from 1 to {MAX_WAIT_SECONDS}"),
            )
        })?;
    Ok(Step::Wait { seconds })
}

fn parse_notify(
    item: &Json,
    object: &[(String, Json)],
    index: usize,
    earlier: &[Step],
) -> Result<Step, FieldError> {
    only_step_fields(object, &["kind", "text"], index)?;
    let text = match item.get("text") {
        None | Some(Json::Null) => None,
        Some(Json::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.chars().count() > MAX_NOTIFY_TEXT {
                return Err(FieldError::invalid(
                    &format!("steps[{index}].text"),
                    format!("notify text is longer than {MAX_NOTIFY_TEXT} characters"),
                ));
            } else if trimmed.contains('\0') {
                return Err(FieldError::invalid(
                    &format!("steps[{index}].text"),
                    "notify text must not contain NUL",
                ));
            } else {
                Some(trimmed.to_string())
            }
        }
        Some(_) => {
            return Err(FieldError::invalid(
                &format!("steps[{index}].text"),
                "notify text must be a string",
            ));
        }
    };
    if text.is_none()
        && !earlier
            .iter()
            .any(|step| matches!(step, Step::AgentTurn { .. }))
    {
        return Err(FieldError::new(
            "notify_needs_answer",
            &format!("steps[{index}]"),
            "A notify step with no text needs an earlier Ask step.",
        ));
    }
    Ok(Step::Notify { text })
}

fn parse_condition(
    item: &Json,
    object: &[(String, Json)],
    index: usize,
) -> Result<Step, FieldError> {
    only_step_fields(object, &["kind", "check", "url"], index)?;
    let check = item.get("check").and_then(Json::as_str).unwrap_or("");
    if check != "page_changed" {
        return Err(FieldError::new(
            "invalid_condition",
            &format!("steps[{index}].check"),
            "check must be page_changed; conditions are fixed and never scripts",
        ));
    }
    let url = item
        .get("url")
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .ok_or_else(|| {
            FieldError::new(
                "condition_needs_page",
                &format!("steps[{index}].url"),
                "The condition needs a page to compare with. Choose a site or remove the condition.",
            )
        })?;
    if !valid_page_url(url) {
        return Err(FieldError::invalid(
            &format!("steps[{index}].url"),
            "the condition page must be an http or https address without a user name",
        ));
    }
    Ok(Step::Condition {
        url: url.to_string(),
    })
}

fn valid_page_url(url: &str) -> bool {
    if url.len() > MAX_URL || url.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return false;
    }
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    let Some(rest) = rest else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    !authority.is_empty() && !authority.contains('@')
}

pub fn steps_to_json(steps: &[Step]) -> Json {
    Json::Array(steps.iter().map(step_to_json).collect())
}

pub fn step_to_json(step: &Step) -> Json {
    match step {
        Step::AgentTurn { instruction } => Json::object(vec![
            ("kind", Json::string("agent_turn")),
            ("instruction", Json::string(instruction)),
        ]),
        Step::Wait { seconds } => Json::object(vec![
            ("kind", Json::string("wait")),
            ("seconds", Json::from(*seconds)),
        ]),
        Step::Notify { text: Some(text) } => Json::object(vec![
            ("kind", Json::string("notify")),
            ("text", Json::string(text)),
        ]),
        Step::Notify { text: None } => Json::object(vec![("kind", Json::string("notify"))]),
        Step::Condition { url } => Json::object(vec![
            ("kind", Json::string("condition")),
            ("check", Json::string("page_changed")),
            ("url", Json::string(url)),
        ]),
    }
}
