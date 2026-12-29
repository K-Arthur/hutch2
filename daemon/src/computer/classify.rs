//! What a browser action does, judged by Hutch from the page it acts on and
//! never from what the page or the model says about it. The class and target
//! go to PolicyGate; Pay, Sign and Delete are then refused at the tool path.

use std::path::Path;

use hutch_policy::{ActionClass, TargetKind};

use super::page::{Element, Page, web_url};
use crate::json::Json;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Classified {
    pub class: ActionClass,
    pub target_kind: TargetKind,
    pub target: String,
    pub display: String,
    pub summary: String,
    pub reversible: bool,
    /// A readable sentence for the approval card, never page text.
    pub sentence: String,
    /// The element's role and name for a computer approval target.
    pub target_role: Option<String>,
    pub target_name: Option<String>,
    /// The page address shown on the approval target.
    pub target_url: Option<String>,
}

/// Words on a control that make a click that class. Checked in this order, so
/// "Pay and send" is Pay. Matched on whole words of the element's name.
const PAY: &[&str] = &[
    "pay",
    "buy",
    "purchase",
    "checkout",
    "check out",
    "place order",
    "order now",
    "subscribe",
    "donate",
    "confirm payment",
    "complete purchase",
];
const SIGN: &[&str] = &["sign", "e-sign", "esign", "signature", "agree and sign"];
const DELETE: &[&str] = &[
    "delete",
    "remove",
    "erase",
    "deactivate",
    "close account",
    "cancel account",
];
const SEND: &[&str] = &[
    "send", "post", "publish", "submit", "reply", "comment", "share", "invite", "tweet",
];
/// Field names a model never types into, whatever the page calls them.
pub(super) const SECRET_FIELDS: &[&str] = &[
    "password",
    "passcode",
    "passphrase",
    "pin",
    "one-time code",
    "verification code",
    "security code",
    "card number",
    "cvv",
    "cvc",
    "otp",
    "2fa",
    "secret",
    "secret key",
    "api key",
    "access key",
    "private key",
    "token",
    "auth token",
    "bearer token",
    "recovery code",
    "backup code",
    "seed phrase",
    "ssn",
    "social security",
    "iban",
    "routing number",
    "account number",
];

/// What Hutch may read for a call: the policy workspace for uploads and the
/// app data folder plus assistant id for downloads.
pub struct CallContext<'a> {
    pub workspace: &'a Path,
    pub app_data: &'a Path,
    pub bot_id: &'a str,
}

/// The class and target of one tool call, judged before the gate.
pub fn call(
    page: &Page,
    tool: &str,
    arguments: &Json,
    ctx: &CallContext<'_>,
) -> Result<Classified, String> {
    let text = |key: &str| {
        arguments
            .get(key)
            .and_then(Json::as_str)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| format!("{key} is required"))
    };
    match tool {
        super::catalog::OPEN => open(text("url")?),
        super::catalog::SNAPSHOT => snapshot(page),
        super::catalog::CLICK => click(page, text("ref")?),
        super::catalog::FILL => {
            let (reference, value) = super::classify_parse::parse_fill(arguments)?;
            fill(page, &reference, &value)
        }
        super::catalog::PRESS => {
            let key = super::classify_parse::parse_key(arguments)?;
            press(page, &key)
        }
        super::catalog::BACK => back(page),
        other => super::classify_actions::classify_other(page, other, arguments, ctx),
    }
}

pub(super) fn has_phrase(name: &str, phrases: &[&str]) -> bool {
    let words: Vec<String> = name
        .to_lowercase()
        .split(|ch: char| !ch.is_alphanumeric() && ch != '-')
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect();
    phrases.iter().any(|phrase| {
        let parts: Vec<&str> = phrase.split(' ').collect();
        words
            .windows(parts.len())
            .any(|window| window == parts.as_slice())
    })
}

fn class_of_control(element: &Element) -> ActionClass {
    let name = element.name.as_str();
    if has_phrase(name, PAY) {
        ActionClass::Pay
    } else if has_phrase(name, SIGN) {
        ActionClass::Sign
    } else if has_phrase(name, DELETE) {
        ActionClass::Delete
    } else if has_phrase(name, SEND) {
        ActionClass::Send
    } else {
        ActionClass::Network
    }
}

pub(super) fn on_page(page: &Page) -> Result<super::page::WebUrl, String> {
    let url = page
        .url
        .as_deref()
        .ok_or("no page is open; open one with computer_open first")?;
    web_url(url)
}

pub(super) fn element<'a>(page: &'a Page, reference: &str) -> Result<&'a Element, String> {
    let key = reference.trim().trim_start_matches('@');
    page.refs.get(key).ok_or_else(|| {
        if page.taken_over {
            "the person had control of this browser, so the page may have changed; take computer_snapshot again"
                .to_string()
        } else {
            format!("{reference} is not on the last snapshot; take computer_snapshot first")
        }
    })
}

pub(super) fn classified(class: ActionClass, url: &str, host: &str, summary: String) -> Classified {
    Classified {
        class,
        target_kind: TargetKind::Url,
        target: url.to_string(),
        display: format!("page on {host}"),
        summary: summary.chars().take(120).collect(),
        reversible: matches!(class, ActionClass::Read),
        sentence: summary.chars().take(160).collect(),
        target_role: None,
        target_name: None,
        target_url: Some(url.to_string()),
    }
}

pub(super) fn with_element(
    mut judged: Classified,
    element: &Element,
    url: &str,
    sentence: String,
) -> Classified {
    judged.target_role = Some(element.role.clone());
    judged.target_name = Some(element.name.clone());
    judged.target_url = Some(url.to_string());
    judged.sentence = sentence.chars().take(160).collect();
    judged
}

pub fn open(url: &str) -> Result<Classified, String> {
    let url = web_url(url)?;
    let mut judged = classified(
        ActionClass::Network,
        &url.url,
        &url.host,
        format!("open {}", url.url),
    );
    judged.sentence = format!("Open {}", url.url);
    Ok(judged)
}

pub fn snapshot(page: &Page) -> Result<Classified, String> {
    let url = on_page(page)?;
    let mut judged = classified(
        ActionClass::Read,
        &url.url,
        &url.host,
        format!("read the page on {}", url.host),
    );
    judged.sentence = format!("Read the page on {}", url.host);
    Ok(judged)
}

/// A click on a link goes where the link goes; a click on anything else acts
/// on the current page, classed by what its label says it does.
pub fn click(page: &Page, reference: &str) -> Result<Classified, String> {
    let current = on_page(page)?;
    let element = element(page, reference)?;
    let summary = format!("click {} \"{}\"", element.role, element.name);
    if element.role == "link"
        && let Some(destination) = element.url.as_deref()
        && let Ok(destination) = web_url(destination)
    {
        let sentence = format!(
            "Click \u{201c}{}\u{201d} on {}",
            element.name, destination.host
        );
        let judged = classified(
            class_of_control(element),
            &destination.url,
            &destination.host,
            summary,
        );
        return Ok(with_element(judged, element, &destination.url, sentence));
    }
    let sentence = format!("Click \u{201c}{}\u{201d} on {}", element.name, current.host);
    let judged = classified(
        class_of_control(element),
        &current.url,
        &current.host,
        summary,
    );
    Ok(with_element(judged, element, &current.url, sentence))
}

pub fn fill(page: &Page, reference: &str, text: &str) -> Result<Classified, String> {
    let current = on_page(page)?;
    let element = element(page, reference)?;
    if !page.fields_checked {
        return Err(
            "Hutch could not check which fields on this page are secret, so it types into none of them"
                .to_string(),
        );
    }
    if element.protected || has_phrase(&element.name, SECRET_FIELDS) {
        return Err(format!(
            "\"{}\" looks like a password, card or code field; the person types those themselves",
            element.name
        ));
    }
    let summary = format!(
        "type {} characters into \"{}\"",
        text.chars().count(),
        element.name
    );
    let sentence = format!(
        "Type {} characters into \u{201c}{}\u{201d} on {}",
        text.chars().count(),
        element.name,
        current.host
    );
    let judged = classified(ActionClass::Network, &current.url, &current.host, summary);
    Ok(with_element(judged, element, &current.url, sentence))
}

/// Enter can submit a form, so it is classed as a send; other keys act on
/// the page.
pub fn press(page: &Page, key: &str) -> Result<Classified, String> {
    let current = on_page(page)?;
    let lowered = key.to_ascii_lowercase();
    let submits = lowered
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|part| {
            matches!(
                part,
                "enter" | "return" | "numpadenter" | "space" | "spacebar"
            )
        });
    let class = if submits {
        ActionClass::Send
    } else {
        ActionClass::Network
    };
    let mut judged = classified(class, &current.url, &current.host, format!("press {key}"));
    judged.sentence = format!("Press {key} on {}", current.host);
    Ok(judged)
}

pub fn back(page: &Page) -> Result<Classified, String> {
    let current = on_page(page)?;
    let mut judged = classified(
        ActionClass::Network,
        &current.url,
        &current.host,
        "go back".to_string(),
    );
    judged.sentence = format!("Go back on {}", current.host);
    Ok(judged)
}

#[cfg(test)]
#[path = "classify_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "classify_action_tests.rs"]
mod action_tests;
