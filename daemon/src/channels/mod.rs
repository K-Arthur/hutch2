//! Local messaging channel surfaces: the user's own Telegram bot and mailbox
//! as request surfaces over Hutch's existing run, policy and approval path.

mod approval_prompt;
pub(crate) mod compose;
pub mod config;
mod email;
mod identity;
mod jobs;
mod mail;
pub(crate) mod mime;
mod prompts;
mod records;
mod state;
mod telegram;
mod telegram_api;
mod telegram_approval;
mod telegram_callback;
#[cfg(test)]
mod tests;

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;

use crate::channel::ChannelState;

pub use config::{
    ChannelsConfig, EmailSettings, TelegramSettings, clear_credential, load_config,
    resolve_credential, resolve_credential_for, save_config,
};
pub use jobs::Incoming;
pub use records::ChannelTarget;

pub(crate) fn handle_incoming(state: &Arc<ChannelState>, incoming: Incoming) -> Vec<String> {
    jobs::handle_incoming(state, incoming)
}

pub(crate) fn spawn(state: Arc<ChannelState>, app_data: &Path) -> io::Result<Vec<JoinHandle<()>>> {
    let config = load_config(app_data).map_err(io::Error::other)?;
    let telegram = config
        .telegram
        .as_ref()
        .filter(|item| item.enabled)
        .map(|item| {
            resolve_credential_for(app_data, &item.credential_ref)
                .map_err(|error| io::Error::other(format!("telegram channel: {error}")))
                .map(|token| (item.clone(), token))
        })
        .transpose()?;
    let email = config
        .email
        .as_ref()
        .filter(|item| item.enabled)
        .map(|item| -> io::Result<_> {
            let password = resolve_credential_for(app_data, &item.password_ref)
                .map_err(|error| io::Error::other(format!("email channel: {error}")))?;
            let smtp_password = match &item.smtp_password_ref {
                Some(reference) => Some(
                    resolve_credential_for(app_data, reference)
                        .map_err(|error| io::Error::other(format!("email smtp: {error}")))?,
                ),
                None => None,
            };
            Ok((item.clone(), password, smtp_password))
        })
        .transpose()?;
    let mut handles = Vec::new();
    if let Some((settings, token)) = telegram {
        handles.extend(telegram::spawn(
            Arc::clone(&state),
            app_data.to_path_buf(),
            settings,
            token,
        ));
    }
    if let Some((settings, password, smtp_password)) = email {
        handles.push(email::spawn(
            Arc::clone(&state),
            app_data.to_path_buf(),
            settings,
            password,
            smtp_password,
        ));
    }
    Ok(handles)
}

pub fn status_json(app_data: &Path) -> Result<crate::json::Json, String> {
    let config = load_config(app_data)?;
    let mut entries = Vec::new();
    entries.push((
        "telegram".to_string(),
        config
            .telegram
            .as_ref()
            .map(|item| {
                crate::json::Json::object(vec![
                    ("enabled", crate::json::Json::from(item.enabled)),
                    (
                        "paired_user_id",
                        crate::json::Json::string(&item.paired_user_id),
                    ),
                    ("chat_id", crate::json::Json::from(item.chat_id.clone())),
                    (
                        "approval_alerts",
                        crate::json::Json::from(item.approval_alerts),
                    ),
                    (
                        "api_base_url",
                        crate::json::Json::string(&item.api_base_url),
                    ),
                    (
                        "credential_ref",
                        crate::json::Json::string(&item.credential_ref),
                    ),
                ])
            })
            .unwrap_or(crate::json::Json::Null),
    ));
    entries.push((
        "email".to_string(),
        config
            .email
            .as_ref()
            .map(|item| {
                crate::json::Json::object(vec![
                    ("enabled", crate::json::Json::from(item.enabled)),
                    ("imap_host", crate::json::Json::string(&item.imap_host)),
                    (
                        "imap_port",
                        crate::json::Json::from(u32::from(item.imap_port)),
                    ),
                    ("folder", crate::json::Json::string(&item.folder)),
                    (
                        "paired_address",
                        crate::json::Json::string(&item.paired_address),
                    ),
                    (
                        "password_ref",
                        crate::json::Json::string(&item.password_ref),
                    ),
                ])
            })
            .unwrap_or(crate::json::Json::Null),
    ));
    Ok(crate::json::Json::Object(entries))
}
