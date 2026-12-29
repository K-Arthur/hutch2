//! Classes and targets for the browser actions added beyond open, snapshot,
//! click, fill, press and back: history, scrolling, select, wait, tabs,
//! upload and download. Parsing lives in classify_parse.rs, so the gate and
//! the executor accept exactly the same arguments.

use std::path::Path;

use hutch_policy::{ActionClass, TargetKind};

use super::catalog;
use super::classify::{
    CallContext, Classified, SECRET_FIELDS, classified, element, has_phrase, on_page, with_element,
};
use super::classify_parse::{
    TabAction, WaitSpec, optional_string, parse_download, parse_scroll, parse_select, parse_tabs,
    parse_upload, parse_wait,
};
use super::page::Page;
use crate::json::Json;

fn current(page: &Page, class: ActionClass, summary: String) -> Result<Classified, String> {
    let url = on_page(page)?;
    let mut judged = classified(class, &url.url, &url.host, summary.clone());
    let mut chars = summary.chars();
    let sentence = match chars.next() {
        Some(first) => format!("{}{} on {}", first.to_uppercase(), chars.as_str(), url.host),
        None => format!("On {}", url.host),
    };
    judged.sentence = sentence.chars().take(160).collect();
    Ok(judged)
}

fn page_sentence(summary: &str, host: &str) -> String {
    let mut chars = summary.chars();
    match chars.next() {
        Some(first) => format!("{}{} on {}", first.to_uppercase(), chars.as_str(), host),
        None => format!("On {host}"),
    }
}

pub(super) fn classify_other(
    page: &Page,
    tool: &str,
    arguments: &Json,
    ctx: &CallContext<'_>,
) -> Result<Classified, String> {
    match tool {
        catalog::FORWARD => current(page, ActionClass::Network, "go forward".to_string()),
        catalog::RELOAD => current(page, ActionClass::Network, "reload the page".to_string()),
        catalog::SCROLL => scroll(page, &parse_scroll(arguments)?),
        catalog::SELECT => select(page, &parse_select(arguments)?),
        catalog::WAIT => wait(page, &parse_wait(arguments)?),
        catalog::TABS => tabs(page, &parse_tabs(arguments)?),
        catalog::UPLOAD => upload(page, arguments, ctx.workspace),
        catalog::DOWNLOAD => download(page, arguments, ctx.app_data, ctx.bot_id),
        other => Err(format!("unknown browser tool {other}")),
    }
}

/// Whether revalidation must read the page again before comparing, because
/// the action names an element from the last snapshot.
pub(super) fn needs_fresh_snapshot(tool: &str, arguments: &Json) -> bool {
    match tool {
        catalog::CLICK | catalog::FILL | catalog::SELECT | catalog::UPLOAD | catalog::DOWNLOAD => {
            true
        }
        catalog::SCROLL => optional_string(arguments, "ref").ok().flatten().is_some(),
        catalog::WAIT => arguments.get("for").and_then(Json::as_str) == Some("selector"),
        _ => false,
    }
}

/// Revalidation after an approval: the class, target, display and summary
/// must be the same action the person approved.
pub(super) fn ensure_same(expected: &Classified, now: &Classified) -> Result<(), String> {
    if expected == now {
        return Ok(());
    }
    Err(format!(
        "the page changed after approval: approved {} on {}, now {} on {}",
        expected.summary, expected.target, now.summary, now.target
    ))
}

fn scroll(page: &Page, spec: &super::classify_parse::ScrollSpec) -> Result<Classified, String> {
    let url = on_page(page)?;
    let summary = match &spec.reference {
        Some(reference) => {
            let named = element(page, reference)?;
            format!(
                "scroll the {} \"{}\" {} {} px",
                named.role, named.name, spec.direction, spec.amount
            )
        }
        None => format!("scroll {} {} px", spec.direction, spec.amount),
    };
    let judged = classified(ActionClass::Network, &url.url, &url.host, summary.clone());
    let sentence = page_sentence(&summary, &url.host);
    match &spec.reference {
        Some(reference) => {
            let named = element(page, reference)?;
            Ok(with_element(judged, named, &url.url, sentence))
        }
        None => Ok(Classified { sentence, ..judged }),
    }
}

fn select(page: &Page, spec: &super::classify_parse::SelectSpec) -> Result<Classified, String> {
    let url = on_page(page)?;
    let field = element(page, &spec.reference)?;
    if !page.fields_checked || field.protected || has_phrase(&field.name, SECRET_FIELDS) {
        return Err(format!(
            "\"{}\" looks like a secret or unverified field; the person changes those themselves",
            field.name
        ));
    }
    let first = spec.values.first().map(String::as_str).unwrap_or("");
    let more = spec.values.len().saturating_sub(1);
    let listed = if more > 0 {
        format!("\"{first}\" and {more} more")
    } else {
        format!("\"{first}\"")
    };
    let summary = format!("choose {listed} in \"{}\"", field.name);
    let judged = classified(ActionClass::Network, &url.url, &url.host, summary.clone());
    let sentence = page_sentence(&summary, &url.host);
    Ok(with_element(judged, field, &url.url, sentence))
}

fn wait(page: &Page, spec: &WaitSpec) -> Result<Classified, String> {
    let url = on_page(page)?;
    let summary = match spec {
        WaitSpec::Text(text) => {
            let short: String = text.chars().take(60).collect();
            format!("wait for the text \"{short}\"")
        }
        WaitSpec::Selector { reference, .. } => {
            let named = element(page, reference)?;
            format!("wait for the {} \"{}\"", named.role, named.name)
        }
        WaitSpec::Load(state) => format!("wait for the page to reach {state}"),
        WaitSpec::Ms(ms) => format!("wait {ms} ms"),
    };
    let judged = classified(ActionClass::Read, &url.url, &url.host, summary.clone());
    let sentence = page_sentence(&summary, &url.host);
    match spec {
        WaitSpec::Selector { reference, .. } => {
            let named = element(page, reference)?;
            Ok(with_element(judged, named, &url.url, sentence))
        }
        _ => Ok(Classified { sentence, ..judged }),
    }
}

fn tabs(page: &Page, action: &TabAction) -> Result<Classified, String> {
    match action {
        TabAction::List => current(page, ActionClass::Read, "list the open tabs".to_string()),
        TabAction::New(url) => {
            let url = super::page::web_url(url)?;
            let summary = format!("open {} in a new tab", url.url);
            let mut judged = classified(ActionClass::Network, &url.url, &url.host, summary.clone());
            judged.sentence = page_sentence(&summary, &url.host);
            Ok(judged)
        }
        TabAction::Switch(tab) => {
            current(page, ActionClass::Network, format!("switch to tab {tab}"))
        }
        TabAction::Close(tab) => current(
            page,
            ActionClass::Network,
            match tab {
                Some(tab) => format!("close tab {tab}"),
                None => "close the current tab".to_string(),
            },
        ),
    }
}

fn upload(page: &Page, arguments: &Json, workspace: &Path) -> Result<Classified, String> {
    let spec = parse_upload(arguments, workspace)?;
    let field = element(page, &spec.reference)?;
    let summary = format!(
        "upload {} file(s) ({}) into \"{}\"",
        spec.names.len(),
        spec.names.join(", "),
        field.name
    );
    let url = on_page(page)?;
    let judged = classified(ActionClass::Send, &url.url, &url.host, summary.clone());
    let sentence = page_sentence(&summary, &url.host);
    Ok(with_element(judged, field, &url.url, sentence))
}

fn download(
    page: &Page,
    arguments: &Json,
    app_data: &Path,
    bot_id: &str,
) -> Result<Classified, String> {
    let spec = parse_download(arguments, app_data, bot_id, true)?;
    let named = element(page, &spec.reference)?;
    let url = on_page(page)?;
    let summary = format!("download {} from {}", spec.name, url.host);
    Ok(Classified {
        class: ActionClass::Write,
        target_kind: TargetKind::Path,
        target: spec.dest.to_string_lossy().to_string(),
        display: format!("downloads folder file {}", spec.name),
        summary: summary.chars().take(120).collect(),
        reversible: false,
        sentence: format!("Download {} from {}", spec.name, url.host)
            .chars()
            .take(160)
            .collect(),
        target_role: Some(named.role.clone()),
        target_name: Some(named.name.clone()),
        target_url: Some(url.url),
    })
}
