//! IMAP thread retrieval by RFC Message-ID references.

use crate::json::Json;

use super::super::super::service::MailService;
use super::super::super::types::{MailError, MailResult, ThreadView};
use super::ops::map_imap_error;
use super::read::{fetch_full, message_view, parse_search_uids, search_command};
use super::{ImapConfig, escape_quoted};

const MAX_THREAD_MESSAGES: usize = 50;

pub fn thread(
    service: &MailService,
    account: &Json,
    thread_id: &str,
    folder: Option<&str>,
) -> MailResult<ThreadView> {
    let config = super::config_from_account(service, account)?;
    let folder = folder.filter(|value| !value.is_empty()).unwrap_or("INBOX");
    let uids = thread_uids(&config, folder, thread_id)?;
    if uids.is_empty() {
        return Err(MailError::not_found(
            "thread_not_found",
            format!("IMAP folder {folder} has no thread {thread_id}"),
        ));
    }
    build_thread(&config, folder, thread_id, &uids)
}

fn build_thread(
    config: &ImapConfig,
    folder: &str,
    thread_id: &str,
    uids: &[u32],
) -> MailResult<ThreadView> {
    let mut views = Vec::new();
    for uid in uids.iter().take(MAX_THREAD_MESSAGES) {
        let (parsed, seen) =
            fetch_full(config, folder, *uid).map_err(|error| map_imap_error(error, "IMAP"))?;
        let mut view = message_view(folder, *uid, &parsed, seen, Some(parsed.body_text.clone()));
        view.thread_id = thread_id.to_string();
        views.push(view);
    }
    let subject = views
        .first()
        .map(|view| view.subject.clone())
        .unwrap_or_default();
    let mut participants = Vec::new();
    let mut labels = Vec::new();
    let message_ids = views.iter().map(|view| view.id.clone()).collect();
    for view in &views {
        if !view.from.is_empty() && !participants.contains(&view.from) {
            participants.push(view.from.clone());
        }
        for address in view.to.iter().chain(view.cc.iter()) {
            if !participants.contains(address) {
                participants.push(address.clone());
            }
        }
    }
    labels.extend(
        views
            .first()
            .map(|view| view.labels.clone())
            .unwrap_or_default(),
    );
    Ok(ThreadView {
        id: thread_id.to_string(),
        subject,
        participants,
        message_ids,
        labels,
        messages: views,
    })
}

pub(super) fn thread_uids(
    config: &ImapConfig,
    folder: &str,
    thread_id: &str,
) -> MailResult<Vec<u32>> {
    if thread_id.is_empty() || thread_id.len() > 320 || thread_id.chars().any(char::is_control) {
        return Err(MailError::bad_request("thread id is malformed"));
    }
    if let Some(uid) = thread_id
        .strip_prefix("imap-uid-")
        .and_then(|value| value.parse::<u32>().ok())
    {
        return Ok(vec![uid]);
    }
    let bare = thread_id.trim_matches(['<', '>']);
    let id = format!("<{}>", escape_quoted(bare));
    let command = format!(
        "UID SEARCH OR HEADER \"Message-ID\" \"{id}\" OR HEADER \"In-Reply-To\" \"{id}\" HEADER \"References\" \"{id}\""
    );
    let output = search_command(config, folder, &command)?;
    Ok(parse_search_uids(&output))
}
