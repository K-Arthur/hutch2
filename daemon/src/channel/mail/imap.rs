//! IMAP account save route helper: validation already succeeded.

use std::sync::Arc;

use crate::json::Json;

use super::super::ChannelState;

pub(super) fn save(
    state: &Arc<ChannelState>,
    config: &crate::mail::providers::ImapConfig,
    validation: &Json,
) -> crate::mail::types::MailResult<Json> {
    let reconnect_id = config.account_id.clone();
    if let Some(existing_id) = &reconnect_id {
        crate::mail::accounts::find(&state.mail, existing_id)?;
    }
    let id = reconnect_id
        .clone()
        .unwrap_or_else(|| crate::mail::store::new_id("acct"));
    let previous = reconnect_id
        .as_ref()
        .and_then(|_| crate::mail::credentials::load_password(&*state.mail.credentials, &id).ok());
    let password = crate::mail::credentials::MailPassword {
        password: config.password.clone(),
        smtp_password: Some(config.smtp_password.clone()),
    };
    crate::mail::credentials::store_password(&*state.mail.credentials, &id, &password)?;
    let now = crate::time::now_rfc3339();
    let capabilities = validation
        .get("capabilities")
        .cloned()
        .unwrap_or_else(|| crate::mail::types::Capabilities::all().to_json());
    let folders = validation
        .get("folders")
        .cloned()
        .unwrap_or_else(|| Json::Array(Vec::new()));
    let record = build_record(&id, config, capabilities, folders, &now);
    if reconnect_id.is_some() {
        return match update_existing(state, &id, record, &config.warnings) {
            Ok(view) => Ok(view),
            Err(error) => {
                restore_password(&*state.mail.credentials, &id, previous);
                Err(error)
            }
        };
    }
    match crate::mail::accounts::insert_imap_record(&state.mail, record, true) {
        Ok(view) => Ok(with_warnings(view, &config.warnings)),
        Err(error) => {
            let _ = crate::mail::credentials::remove_password(&*state.mail.credentials, &id);
            Err(error)
        }
    }
}

fn restore_password(
    credentials: &dyn crate::provider::CredentialStore,
    id: &str,
    previous: Option<crate::mail::credentials::MailPassword>,
) {
    match previous {
        Some(password) => {
            let _ = crate::mail::credentials::store_password(credentials, id, &password);
        }
        None => {
            let _ = crate::mail::credentials::remove_password(credentials, id);
        }
    }
}

fn update_existing(
    state: &Arc<ChannelState>,
    id: &str,
    record: Json,
    warnings: &[String],
) -> crate::mail::types::MailResult<Json> {
    let saved = crate::mail::accounts::mutate(&state.mail, |accounts, _| {
        let Some(slot) = crate::mail::store::find_item_mut(accounts, "id", id) else {
            return Err(crate::mail::types::MailError::not_found(
                "account_not_found",
                format!("email account {id} does not exist"),
            ));
        };
        let created = slot.get("created_at").cloned();
        let is_default = slot.get("is_default").cloned();
        *slot = record.clone();
        if let Some(created) = created {
            set_field(slot, "created_at", created);
        }
        if let Some(is_default) = is_default {
            set_field(slot, "is_default", is_default);
        }
        Ok(id.to_string())
    });
    saved.map(|view| {
        with_warnings(
            crate::mail::accounts::account_view(&*state.mail.credentials, &view),
            warnings,
        )
    })
}

fn set_field(item: &mut Json, key: &str, value: Json) {
    if let Json::Object(entries) = item {
        if let Some(entry) = entries.iter_mut().find(|(name, _)| name == key) {
            entry.1 = value;
        } else {
            entries.push((key.to_string(), value));
        }
    }
}

fn build_record(
    id: &str,
    config: &crate::mail::providers::ImapConfig,
    capabilities: Json,
    folders: Json,
    now: &str,
) -> Json {
    Json::object(vec![
        ("id", Json::string(id)),
        ("provider", Json::string("imap_smtp")),
        ("email", Json::string(&config.email)),
        ("display_name", Json::from(config.display_name.clone())),
        ("auth_kind", Json::string("password")),
        ("status", Json::string("connected")),
        ("is_default", Json::from(false)),
        ("scopes_granted", Json::Array(Vec::new())),
        ("capabilities", capabilities),
        ("folders", folders),
        ("labels", Json::Array(Vec::new())),
        ("last_checked_at", Json::string(now)),
        ("last_error", Json::Null),
        (
            "credential_ref",
            Json::string(crate::mail::credentials::password_ref(id)),
        ),
        (
            "smtp_credential_ref",
            Json::string(crate::mail::credentials::smtp_ref(id)),
        ),
        ("imap_host", Json::string(&config.imap_host)),
        ("imap_port", Json::from(config.imap_port)),
        ("imap_tls", Json::from(config.imap_tls)),
        ("imap_username", Json::string(&config.imap_username)),
        ("smtp_host", Json::string(&config.smtp_host)),
        ("smtp_port", Json::from(config.smtp_port)),
        ("smtp_tls", Json::from(config.smtp_tls)),
        ("smtp_username", Json::string(&config.smtp_username)),
        ("from_address", Json::string(&config.from_address)),
        ("created_at", Json::string(now)),
        ("updated_at", Json::string(now)),
    ])
}

fn with_warnings(mut view: Json, warnings: &[String]) -> Json {
    if let Json::Object(entries) = &mut view {
        entries.push((
            "warnings".to_string(),
            crate::mail::util::str_array(warnings),
        ));
    }
    view
}
