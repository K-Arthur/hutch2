//! Argument parsing shared by the classifier and the executor for the
//! browser actions beyond open, snapshot, click, fill, press and back.

use std::path::{Path, PathBuf};

use super::page::web_url;
use crate::json::Json;

const MAX_SCROLL: u64 = 5_000;
const MAX_SELECT_VALUES: usize = 20;
const MAX_WAIT_TEXT: usize = 512;
const MAX_WAIT_MS: u64 = 10_000;
const MAX_UPLOAD_FILES: usize = 5;
const MAX_UPLOAD_BYTES: u64 = 25 * 1024 * 1024;
pub(super) const MAX_DOWNLOAD_BYTES: u64 = 50 * 1024 * 1024;
const MAX_FILE_NAME: usize = 100;
pub(super) const MAX_FILL_TEXT: usize = 10_000;
pub(super) const MAX_KEY_LEN: usize = 64;
const KEY_MODIFIERS: &str = "control ctrl alt option shift meta cmd command super";
const KEY_BASES: &str = "enter return numpadenter tab escape esc backspace delete insert home end pageup pagedown arrowup arrowdown arrowleft arrowright space spacebar f1 f2 f3 f4 f5 f6 f7 f8 f9 f10 f11 f12";

pub(super) struct ScrollSpec {
    pub direction: String,
    pub amount: u64,
    pub reference: Option<String>,
}

pub(super) struct SelectSpec {
    pub reference: String,
    pub values: Vec<String>,
    pub by: Option<String>,
}

pub(super) enum WaitSpec {
    Text(String),
    Selector {
        reference: String,
        state: Option<String>,
    },
    Load(String),
    Ms(u64),
}

pub(super) enum TabAction {
    List,
    New(String),
    Switch(String),
    Close(Option<String>),
}

pub(super) struct UploadSpec {
    pub reference: String,
    pub files: Vec<PathBuf>,
    pub names: Vec<String>,
}

pub(super) struct DownloadSpec {
    pub reference: String,
    pub name: String,
    pub dest: PathBuf,
}

fn string<'a>(arguments: &'a Json, key: &str) -> Result<&'a str, String> {
    arguments
        .get(key)
        .and_then(Json::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| format!("{key} is required"))
}

pub(super) fn optional_string(arguments: &Json, key: &str) -> Result<Option<String>, String> {
    match arguments.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .map(|text| Some(text.to_string()))
            .ok_or_else(|| format!("{key} must be a string")),
    }
}

fn bounded(text: &str, what: &str, limit: usize) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > limit {
        return Err(format!("{what} must be 1 to {limit} characters"));
    }
    Ok(text.to_string())
}

pub(super) fn parse_fill(arguments: &Json) -> Result<(String, String), String> {
    let reference = string(arguments, "ref")?.to_string();
    let text = arguments
        .get("text")
        .and_then(Json::as_str)
        .ok_or("text is required")?;
    if text.chars().count() > MAX_FILL_TEXT {
        return Err(format!("text must be at most {MAX_FILL_TEXT} characters"));
    }
    Ok((reference, text.to_string()))
}

/// A navigation, editing or function key, with optional modifier chords.
/// Printable characters and clipboard chords are refused: typing secrets or
/// pasting them into a focused field must not bypass `computer_fill`'s
/// secret-field refusal.
fn check_key_parts(key: &str) -> Result<(), String> {
    let parts: Vec<&str> = key.split('+').map(str::trim).collect();
    let Some((base, modifiers)) = parts.split_last() else {
        return Err("key must be 1 to 64 characters".to_string());
    };
    if base.is_empty() || modifiers.iter().any(|part| part.is_empty()) {
        return Err(format!("{key:?} is not a usable key or key chord"));
    }
    let modifiers_ok = modifiers.iter().all(|part| {
        KEY_MODIFIERS
            .split_whitespace()
            .any(|name| name == part.to_ascii_lowercase())
    });
    if !modifiers_ok {
        return Err(format!(
            "{key:?} has a modifier that is not Control, Alt, Shift or Meta"
        ));
    }
    let base = base.to_ascii_lowercase();
    if !KEY_BASES.split_whitespace().any(|name| name == base) {
        return Err(format!(
            "{key:?} types text or is not a supported key; use computer_fill to type text and only navigation, editing or function keys here"
        ));
    }
    Ok(())
}

pub(super) fn parse_key(arguments: &Json) -> Result<String, String> {
    let key = string(arguments, "key")?.trim();
    if key.is_empty() || key.chars().count() > MAX_KEY_LEN {
        return Err(format!("key must be 1 to {MAX_KEY_LEN} characters"));
    }
    if key.chars().any(char::is_control) {
        return Err("key must not contain control characters".to_string());
    }
    check_key_parts(key)?;
    Ok(key.to_string())
}

pub(super) fn parse_scroll(arguments: &Json) -> Result<ScrollSpec, String> {
    let direction = optional_string(arguments, "direction")?
        .unwrap_or_else(|| "down".to_string())
        .to_lowercase();
    if !matches!(direction.as_str(), "up" | "down" | "left" | "right") {
        return Err("direction must be up, down, left or right".to_string());
    }
    let amount = match arguments.get("amount") {
        None => 600,
        Some(value) => value
            .as_u64()
            .filter(|number| (1..=MAX_SCROLL).contains(number))
            .ok_or_else(|| format!("amount must be a whole number from 1 to {MAX_SCROLL}"))?,
    };
    let reference = optional_string(arguments, "ref")?;
    Ok(ScrollSpec {
        direction,
        amount,
        reference,
    })
}

pub(super) fn parse_select(arguments: &Json) -> Result<SelectSpec, String> {
    let reference = string(arguments, "ref")?.to_string();
    let raw = arguments
        .get("values")
        .and_then(Json::as_array)
        .ok_or("values must be a list of option values or labels")?;
    if raw.is_empty() || raw.len() > MAX_SELECT_VALUES {
        return Err(format!("values must list 1 to {MAX_SELECT_VALUES} options"));
    }
    let values = raw
        .iter()
        .filter_map(Json::as_str)
        .map(|value| bounded(value, "each value", 200))
        .collect::<Result<Vec<_>, _>>()?;
    if values.len() != raw.len() {
        return Err("every value must be a string".to_string());
    }
    let by = optional_string(arguments, "by")?;
    if let Some(by) = &by
        && !matches!(by.as_str(), "value" | "label")
    {
        return Err("by must be value or label".to_string());
    }
    Ok(SelectSpec {
        reference,
        values,
        by,
    })
}

pub(super) fn parse_wait(arguments: &Json) -> Result<WaitSpec, String> {
    match string(arguments, "for")? {
        "text" => Ok(WaitSpec::Text(bounded(
            string(arguments, "text")?,
            "text",
            MAX_WAIT_TEXT,
        )?)),
        "selector" => {
            let reference = string(arguments, "ref")?.to_string();
            let state = optional_string(arguments, "state")?;
            if let Some(state) = &state
                && !matches!(
                    state.as_str(),
                    "visible" | "hidden" | "attached" | "detached"
                )
            {
                return Err("state must be visible, hidden, attached or detached".to_string());
            }
            Ok(WaitSpec::Selector { reference, state })
        }
        "load" => {
            let state = optional_string(arguments, "state")?.unwrap_or_else(|| "load".to_string());
            if !matches!(state.as_str(), "load" | "domcontentloaded" | "networkidle") {
                return Err("state must be load, domcontentloaded or networkidle".to_string());
            }
            Ok(WaitSpec::Load(state))
        }
        "ms" => {
            let ms = arguments
                .get("ms")
                .and_then(Json::as_u64)
                .filter(|number| *number <= MAX_WAIT_MS)
                .ok_or_else(|| format!("ms must be a whole number from 0 to {MAX_WAIT_MS}"))?;
            Ok(WaitSpec::Ms(ms))
        }
        other => Err(format!(
            "for must be text, selector, load or ms, not {other}"
        )),
    }
}

fn validate_tab(tab: &str) -> Result<String, String> {
    let tab = tab.trim();
    let valid = !tab.is_empty()
        && tab.len() <= 64
        && tab
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_');
    if !valid {
        return Err("tab must be a tab id or label from computer_tabs list".to_string());
    }
    Ok(tab.to_string())
}

pub(super) fn parse_tabs(arguments: &Json) -> Result<TabAction, String> {
    match string(arguments, "action")? {
        "list" => Ok(TabAction::List),
        "new" => {
            let url = web_url(string(arguments, "url")?)?;
            Ok(TabAction::New(url.url))
        }
        "switch" => Ok(TabAction::Switch(validate_tab(string(arguments, "tab")?)?)),
        "close" => Ok(TabAction::Close(
            optional_string(arguments, "tab")?
                .map(|tab| validate_tab(&tab))
                .transpose()?,
        )),
        other => Err(format!(
            "action must be list, new, switch or close, not {other}"
        )),
    }
}

pub(super) fn parse_upload(arguments: &Json, workspace: &Path) -> Result<UploadSpec, String> {
    let reference = string(arguments, "ref")?.to_string();
    let raw = arguments
        .get("files")
        .and_then(Json::as_array)
        .ok_or("files must be a list of workspace paths")?;
    if raw.is_empty() || raw.len() > MAX_UPLOAD_FILES {
        return Err(format!("files must list 1 to {MAX_UPLOAD_FILES} paths"));
    }
    let root = std::fs::canonicalize(workspace)
        .map_err(|_| "the workspace cannot be resolved, so uploads are refused".to_string())?;
    let mut files = Vec::new();
    let mut names = Vec::new();
    for item in raw {
        let text = item
            .as_str()
            .filter(|text| !text.trim().is_empty())
            .ok_or("every file must be a path string")?;
        let candidate = if Path::new(text).is_absolute() {
            PathBuf::from(text)
        } else {
            root.join(text)
        };
        let canonical = std::fs::canonicalize(&candidate)
            .map_err(|error| format!("{text} cannot be uploaded: {error}"))?;
        if !canonical.starts_with(&root) {
            return Err(format!(
                "{text} is outside the workspace; uploads may only read workspace files"
            ));
        }
        let meta = std::fs::metadata(&canonical)
            .map_err(|error| format!("{text} cannot be uploaded: {error}"))?;
        if !meta.is_file() {
            return Err(format!("{text} is not a regular file"));
        }
        if meta.len() > MAX_UPLOAD_BYTES {
            return Err(format!("{text} is larger than 25 MB"));
        }
        names.push(
            canonical
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("file")
                .to_string(),
        );
        files.push(canonical);
    }
    Ok(UploadSpec {
        reference,
        files,
        names,
    })
}

fn valid_file_name(name: &str) -> Result<String, String> {
    let valid = !name.is_empty()
        && name.len() <= MAX_FILE_NAME
        && !name.starts_with('.')
        && name != ".."
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'));
    if !valid {
        return Err(
            "name must be 1 to 100 letters, digits, dots, dashes or underscores and not start with a dot"
                .to_string(),
        );
    }
    Ok(name.to_string())
}

pub(super) fn parse_download(
    arguments: &Json,
    app_data: &Path,
    bot_id: &str,
    check_exists: bool,
) -> Result<DownloadSpec, String> {
    crate::bots::config::validate_bot_id(bot_id)
        .map_err(|error| format!("invalid assistant id: {error}"))?;
    let reference = string(arguments, "ref")?.to_string();
    let name = match optional_string(arguments, "name")? {
        Some(name) => valid_file_name(name.trim())?,
        None => "download".to_string(),
    };
    let dest = app_data
        .join("computer")
        .join("downloads")
        .join(bot_id)
        .join(&name);
    if check_exists {
        match std::fs::symlink_metadata(&dest) {
            Ok(_) => {
                return Err(format!(
                    "a download named {name} already exists; choose another name"
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!("cannot check the download path: {error}"));
            }
        }
    }
    Ok(DownloadSpec {
        reference,
        name,
        dest,
    })
}
