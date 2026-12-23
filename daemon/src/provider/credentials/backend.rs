//! The process-backed secret store: environment variables, the OS keychain
//! through `secret-tool`, and the permissioned file fallback. Only validated
//! `SecretRequest` values reach this module; the reference has already passed
//! the operation allowlist.

use std::path::Path;

use super::allowlist::{SecretAction, SecretReply, SecretRequest};
use super::allowlist::{SecretSlot::Env, SecretSlot::Keychain};
use super::file_store;
use super::keychain_tool::{self as keychain, Slot};

pub(super) fn execute(
    request: &SecretRequest,
    app_data: Option<&Path>,
    force_file: bool,
) -> Result<SecretReply, String> {
    match request.slot() {
        Env { name } => execute_env(request.action(), name, request.reference()),
        Keychain {
            service,
            provider,
            bot,
        } => execute_keychain(
            request.action(),
            &Slot {
                service,
                provider,
                bot: bot.as_deref(),
            },
            request.reference(),
            request.secret(),
            app_data,
            force_file,
        ),
    }
}

fn execute_env(action: SecretAction, name: &str, reference: &str) -> Result<SecretReply, String> {
    match action {
        SecretAction::Resolve => {
            let value = std::env::var(name)
                .map_err(|_| format!("credential {reference} is not set in the environment"))?;
            if value.is_empty() {
                return Err(format!("credential {reference} is empty"));
            }
            Ok(SecretReply::Value(value))
        }
        SecretAction::Store => Err(format!(
            "cannot write {reference}; environment credentials are supplied by the process"
        )),
        SecretAction::Remove => Err(format!(
            "cannot remove {reference}; environment credentials are supplied by the process"
        )),
        SecretAction::Present => Ok(SecretReply::Present(
            std::env::var(name).is_ok_and(|value| !value.is_empty()),
        )),
    }
}

fn execute_keychain(
    action: SecretAction,
    slot: &Slot<'_>,
    reference: &str,
    secret: Option<&str>,
    app_data: Option<&Path>,
    force_file: bool,
) -> Result<SecretReply, String> {
    if force_file {
        return execute_file(action, slot, reference, secret, app_data);
    }
    match action {
        SecretAction::Resolve => match keychain::lookup(slot, reference) {
            Ok(value) => Ok(SecretReply::Value(value)),
            Err(keychain_error) => match file_store::lookup(app_data, &slot.file_key()) {
                Ok(Some(value)) => Ok(SecretReply::Value(value)),
                Ok(None) => Err(keychain_error),
                Err(file_error) => Err(format!("{keychain_error}; {file_error}")),
            },
        },
        SecretAction::Store => {
            let secret = non_empty_secret(secret)?;
            match keychain::store(slot, reference, secret) {
                Ok(()) => {
                    if let Err(error) = file_store::remove(app_data, &slot.file_key()) {
                        eprintln!("hutch credentials: cannot clear a stale file secret: {error}");
                    }
                    Ok(SecretReply::Stored)
                }
                Err(keychain_error) => {
                    match file_store::store(app_data, &slot.file_key(), secret) {
                        Ok(()) => Ok(SecretReply::Stored),
                        Err(file_error) => Err(format!("{keychain_error}; {file_error}")),
                    }
                }
            }
        }
        SecretAction::Remove => {
            let keychain = keychain::clear(slot, reference);
            let file = file_store::remove(app_data, &slot.file_key());
            match (keychain, file) {
                (Ok(keychain), Ok(file)) => Ok(SecretReply::Removed(keychain || file)),
                (Ok(_), Err(error)) | (Err(error), Ok(_)) => Err(error),
                (Err(keychain), Err(file)) => Err(format!("{keychain}; {file}")),
            }
        }
        SecretAction::Present => {
            if keychain::present(slot) {
                return Ok(SecretReply::Present(true));
            }
            file_store::present(app_data, &slot.file_key()).map(SecretReply::Present)
        }
    }
}

fn execute_file(
    action: SecretAction,
    slot: &Slot<'_>,
    reference: &str,
    secret: Option<&str>,
    app_data: Option<&Path>,
) -> Result<SecretReply, String> {
    let key = slot.file_key();
    match action {
        SecretAction::Resolve => file_store::lookup(app_data, &key)?
            .map(SecretReply::Value)
            .ok_or_else(|| {
                format!("credential {reference} is not available in the Hutch secret file")
            }),
        SecretAction::Store => {
            let secret = non_empty_secret(secret)?;
            file_store::store(app_data, &key, secret).map(|_| SecretReply::Stored)
        }
        SecretAction::Remove => file_store::remove(app_data, &key).map(SecretReply::Removed),
        SecretAction::Present => file_store::present(app_data, &key).map(SecretReply::Present),
    }
}

fn non_empty_secret(secret: Option<&str>) -> Result<&str, String> {
    secret
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "refusing to store an empty credential".to_string())
}
