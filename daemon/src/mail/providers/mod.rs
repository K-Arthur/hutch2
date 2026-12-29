//! Provider dispatch for Gmail, Microsoft 365 and IMAP/SMTP. Every error is
//! scrubbed and recorded on the account without ever exposing a secret.

use crate::json::Json;

use super::accounts;
use super::profile::resolve_account_provider;
use super::service::MailService;
use super::types::{
    ActionOutcome, ActionRequest, MailError, MailResult, OutgoingMessage, ProviderKind, SearchPage,
    SearchQuery, SendReceipt, ThreadView,
};

mod gmail;
mod graph;
mod http;
mod imap;
mod smtp;

pub use imap::validate as imap_validate;
pub use imap::{ImapConfig, config_from_payload as imap_config_from_payload};

/// Provider-side state persisted before the actual send so a retry never
/// creates a second message. Only draft ids / message ids, never secrets.
#[derive(Clone, Debug, Default)]
pub struct PreparedSend {
    pub provider_draft_id: Option<String>,
    pub provider_thread_id: Option<String>,
    pub provider_message_id: Option<String>,
    pub internet_message_id: Option<String>,
}

impl PreparedSend {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            (
                "provider_draft_id",
                Json::from(self.provider_draft_id.clone()),
            ),
            (
                "provider_thread_id",
                Json::from(self.provider_thread_id.clone()),
            ),
            (
                "provider_message_id",
                Json::from(self.provider_message_id.clone()),
            ),
            (
                "internet_message_id",
                Json::from(self.internet_message_id.clone()),
            ),
        ])
    }

    pub fn from_json(value: &Json) -> Self {
        let text = |key: &str| {
            value
                .get(key)
                .and_then(Json::as_str)
                .filter(|item| !item.is_empty())
                .map(str::to_string)
        };
        Self {
            provider_draft_id: text("provider_draft_id"),
            provider_thread_id: text("provider_thread_id"),
            provider_message_id: text("provider_message_id"),
            internet_message_id: text("internet_message_id"),
        }
    }
}

fn provider_of(account: &Json) -> MailResult<ProviderKind> {
    resolve_account_provider(account)
        .ok_or_else(|| MailError::new(500, "account_provider_missing", "account has no provider"))
}

fn note_error(service: &MailService, account: &Json, error: MailError) -> MailError {
    let mut error = error;
    error.message = service.scrub_text(&error.message);
    let id = account.get("id").and_then(Json::as_str).unwrap_or("");
    let status = match error.code.as_str() {
        "auth_expired" | "oauth_denied" | "account_expired" => Some("expired"),
        "permission_denied" => Some("permission_denied"),
        "provider_unavailable" | "imap_unreachable" | "smtp_unreachable" | "mail_unreachable" => {
            Some("offline")
        }
        "smtp_auth_failed" | "imap_auth_failed" | "invalid_credentials" => Some("failed"),
        "rate_limited" => None,
        "provider_rejected"
        | "provider_not_found"
        | "imap_command_failed"
        | "imap_fetch_failed" => None,
        _ => None,
    };
    if id.is_empty() || error.status == 400 || error.status == 404 {
        return error;
    }
    accounts::record_provider_error(service, id, &error, status);
    error
}

pub fn test_account(service: &MailService, account: &Json) -> MailResult<Json> {
    let provider = provider_of(account)?;
    let result = match provider {
        ProviderKind::Gmail => gmail::test(service, account),
        ProviderKind::Microsoft365 => graph::test(service, account),
        ProviderKind::ImapSmtp => imap::test(service, account),
    };
    result.map_err(|error| note_error(service, account, error))
}

pub fn folders(service: &MailService, account: &Json) -> MailResult<Json> {
    let provider = provider_of(account)?;
    let result = match provider {
        ProviderKind::Gmail => gmail::folders(service, account),
        ProviderKind::Microsoft365 => graph::folders(service, account),
        ProviderKind::ImapSmtp => imap::folders(service, account),
    };
    result.map_err(|error| note_error(service, account, error))
}

pub fn send_as(service: &MailService, account: &Json) -> MailResult<Json> {
    let provider = provider_of(account)?;
    let result = match provider {
        ProviderKind::Gmail => gmail::send_as(service, account),
        ProviderKind::Microsoft365 => graph::send_as(service, account),
        ProviderKind::ImapSmtp => imap::send_as(service, account),
    };
    result.map_err(|error| note_error(service, account, error))
}

pub fn search(
    service: &MailService,
    account: &Json,
    query: &SearchQuery,
) -> MailResult<SearchPage> {
    let provider = provider_of(account)?;
    let result = match provider {
        ProviderKind::Gmail => gmail::search(service, account, query),
        ProviderKind::Microsoft365 => graph::search(service, account, query),
        ProviderKind::ImapSmtp => imap::search(service, account, query),
    };
    result.map_err(|error| note_error(service, account, error))
}

pub fn thread(
    service: &MailService,
    account: &Json,
    thread_id: &str,
    folder: Option<&str>,
) -> MailResult<ThreadView> {
    let provider = provider_of(account)?;
    let result = match provider {
        ProviderKind::Gmail => gmail::thread(service, account, thread_id),
        ProviderKind::Microsoft365 => graph::thread(service, account, thread_id),
        ProviderKind::ImapSmtp => imap::thread(service, account, thread_id, folder),
    };
    result.map_err(|error| note_error(service, account, error))
}

pub fn prepare_send(
    service: &MailService,
    account: &Json,
    outgoing: &OutgoingMessage,
) -> MailResult<PreparedSend> {
    let provider = provider_of(account)?;
    let result = match provider {
        ProviderKind::Microsoft365 => graph::prepare(service, account, outgoing),
        ProviderKind::Gmail => Ok(PreparedSend {
            internet_message_id: Some(outgoing.message_id.trim_matches(['<', '>']).to_string()),
            ..PreparedSend::default()
        }),
        ProviderKind::ImapSmtp => imap::prepare(service, account, outgoing),
    };
    result.map_err(|error| note_error(service, account, error))
}

pub fn send_prepared(
    service: &MailService,
    account: &Json,
    outgoing: &OutgoingMessage,
    prepared: &PreparedSend,
) -> MailResult<SendReceipt> {
    let provider = provider_of(account)?;
    let result = match provider {
        ProviderKind::Gmail => gmail::send(service, account, outgoing),
        ProviderKind::Microsoft365 => graph::send_prepared(service, account, outgoing, prepared),
        ProviderKind::ImapSmtp => imap::send_prepared(service, account, outgoing, prepared),
    };
    result.map_err(|error| note_error(service, account, error))
}

pub fn reconcile_sent(
    service: &MailService,
    account: &Json,
    local_message_id: &str,
    prepared: &PreparedSend,
) -> MailResult<Option<SendReceipt>> {
    let provider = provider_of(account)?;
    let result = match provider {
        ProviderKind::Gmail => gmail::reconcile_sent(service, account, local_message_id),
        ProviderKind::Microsoft365 => graph::reconcile_sent(service, account, prepared),
        ProviderKind::ImapSmtp => {
            imap::reconcile_sent(service, account, local_message_id, prepared)
        }
    };
    result.map_err(|error| note_error(service, account, error))
}

pub fn apply_action(
    service: &MailService,
    account: &Json,
    request: &ActionRequest,
) -> MailResult<ActionOutcome> {
    let provider = provider_of(account)?;
    let result = match provider {
        ProviderKind::Gmail => gmail::apply_action(service, account, request),
        ProviderKind::Microsoft365 => graph::apply_action(service, account, request),
        ProviderKind::ImapSmtp => imap::apply_action(service, account, request),
    };
    result.map_err(|error| note_error(service, account, error))
}

pub fn undo_action(service: &MailService, account: &Json, undo: &Json) -> MailResult<Vec<String>> {
    let provider = provider_of(account)?;
    let result = match provider {
        ProviderKind::Gmail => gmail::undo_action(service, account, undo),
        ProviderKind::Microsoft365 => graph::undo_action(service, account, undo),
        ProviderKind::ImapSmtp => imap::undo_action(service, account, undo),
    };
    result.map_err(|error| note_error(service, account, error))
}

pub fn revoke(
    service: &MailService,
    account: &Json,
    tokens: Option<&super::credentials::OAuthTokens>,
) -> Json {
    let Ok(provider) = provider_of(account) else {
        return Json::object(vec![
            ("attempted", Json::from(false)),
            ("revoked", Json::from(false)),
            ("error", Json::string("account provider is missing")),
        ]);
    };
    match provider {
        ProviderKind::Gmail => {
            let token = tokens
                .and_then(|item| item.refresh_token.as_deref())
                .or_else(|| tokens.map(|item| item.access_token.as_str()));
            gmail::revoke(service, token)
        }
        ProviderKind::Microsoft365 => graph::revoke(account),
        ProviderKind::ImapSmtp => imap::revoke(account),
    }
}
