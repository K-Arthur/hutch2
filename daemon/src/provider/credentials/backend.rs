//! The process-backed secret backend: environment variables, the OS keychain
//! through `secret-tool`, and the authenticated Vault store for `vault:`
//! references and for the encrypted file fallback when no keychain is
//! available or `HUTCH_CREDENTIAL_STORE=file` is set. Only validated
//! `SecretRequest` values reach this module; the reference has already passed
//! the operation allowlist.

use std::sync::Arc;

use crate::vault::{SecretKind, Vault, VaultError};

use super::allowlist::SecretSlot::{Env, Keychain, Vault as VaultSlot};
use super::allowlist::{SecretAction, SecretReply, SecretRequest};
use super::keychain_tool::{self as keychain, Slot};

type VaultProvider<'a> = &'a dyn Fn() -> Result<Arc<Vault>, String>;

pub(super) fn execute(
    request: &SecretRequest,
    force_file: bool,
    vault: VaultProvider<'_>,
) -> Result<SecretReply, String> {
    match request.slot() {
        Env { name } => execute_env(request.action(), name, request.reference()),
        VaultSlot { reference } => execute_vault(request, reference, vault),
        Keychain {
            service,
            provider,
            bot,
        } => {
            let context = KeychainContext::new(
                request,
                service,
                provider,
                bot.as_deref(),
                force_file,
                vault,
            )?;
            context.execute()
        }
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

fn execute_vault(
    request: &SecretRequest,
    reference: &str,
    vault: VaultProvider<'_>,
) -> Result<SecretReply, String> {
    let vault = vault()?;
    let family = request.family();
    let service = service_for_family(family)?;
    match request.action() {
        SecretAction::Resolve => vault
            .resolve_service(service, family, reference, request.operation())
            .map(SecretReply::Value)
            .map_err(vault_error),
        SecretAction::Store => {
            let secret = request.secret().unwrap_or("");
            vault
                .credential_store(service, family, reference, secret)
                .map(|()| SecretReply::Stored)
                .map_err(vault_error)
        }
        SecretAction::Remove => vault
            .credential_remove(service, family, reference)
            .map(SecretReply::Removed)
            .map_err(vault_error),
        SecretAction::Present => vault
            .credential_present(service, family, reference)
            .map(SecretReply::Present)
            .map_err(vault_error),
    }
}

fn service_for_family(family: &str) -> Result<&'static str, String> {
    SecretKind::from_family(family)
        .and_then(|kind| kind.service())
        .ok_or_else(|| format!("credential family {family} has no Vault service mapping"))
}

fn vault_error(error: VaultError) -> String {
    format!("vault {}: {error}", error.code())
}

struct KeychainContext<'a> {
    action: SecretAction,
    secret: Option<&'a str>,
    reference: &'a str,
    slot: Slot<'a>,
    legacy: LegacySlot<'a>,
    force_file: bool,
}

impl<'a> KeychainContext<'a> {
    fn new(
        request: &'a SecretRequest,
        service: &'a str,
        provider: &'a str,
        bot: Option<&'a str>,
        force_file: bool,
        vault: VaultProvider<'a>,
    ) -> Result<Self, String> {
        let legacy = LegacySlot {
            reference: legacy_reference(service, provider, bot, request.family()),
            service: service_for_family(request.family())?,
            family: request.family(),
            vault,
        };
        Ok(Self {
            action: request.action(),
            secret: request.secret(),
            reference: request.reference(),
            slot: Slot {
                service,
                provider,
                bot,
            },
            legacy,
            force_file,
        })
    }

    fn execute(&self) -> Result<SecretReply, String> {
        match self.action {
            SecretAction::Resolve => self.resolve(),
            SecretAction::Store => self.store(),
            SecretAction::Remove => self.remove(),
            SecretAction::Present => self.present(),
        }
    }

    fn resolve(&self) -> Result<SecretReply, String> {
        if self.force_file {
            return self
                .legacy
                .resolve_or_error(format!("credential {} is not available", self.reference));
        }
        match keychain::lookup(&self.slot, self.reference) {
            Ok(value) => Ok(SecretReply::Value(value)),
            Err(error) => self.legacy.resolve_or_error(error),
        }
    }

    fn store(&self) -> Result<SecretReply, String> {
        let secret = self.secret.unwrap_or("");
        if self.force_file {
            return self.legacy.store(secret, String::new());
        }
        match keychain::store(&self.slot, self.reference, secret) {
            Ok(()) => {
                let _ = self.legacy.remove();
                Ok(SecretReply::Stored)
            }
            Err(error) => self.legacy.store(secret, error),
        }
    }

    fn remove(&self) -> Result<SecretReply, String> {
        let mut removed = false;
        let mut errors = Vec::new();
        if !self.force_file {
            match keychain::clear(&self.slot, self.reference) {
                Ok(cleared) => removed = cleared,
                Err(error) => errors.push(error),
            }
        }
        match self.legacy.remove() {
            Ok(cleared) => removed = removed || cleared,
            Err(error) => errors.push(error),
        }
        if errors.is_empty() {
            Ok(SecretReply::Removed(removed))
        } else {
            Err(errors.join("; "))
        }
    }

    fn present(&self) -> Result<SecretReply, String> {
        if !self.force_file && keychain::present(&self.slot) {
            return Ok(SecretReply::Present(true));
        }
        self.legacy.present().map(SecretReply::Present)
    }
}

struct LegacySlot<'a> {
    reference: String,
    service: &'static str,
    family: &'static str,
    vault: VaultProvider<'a>,
}

impl LegacySlot<'_> {
    fn present(&self) -> Result<bool, String> {
        let vault = (self.vault)()?;
        vault
            .credential_present(self.service, self.family, &self.reference)
            .map_err(vault_error)
    }

    fn remove(&self) -> Result<bool, String> {
        let vault = (self.vault)()?;
        vault
            .credential_remove(self.service, self.family, &self.reference)
            .map_err(vault_error)
    }

    fn resolve_or_error(&self, missing_error: String) -> Result<SecretReply, String> {
        if !self.present()? {
            return Err(missing_error);
        }
        let vault = (self.vault)()?;
        let value = vault
            .resolve_service(
                self.service,
                self.family,
                &self.reference,
                "credential.fallback",
            )
            .map_err(vault_error)?;
        Ok(SecretReply::Value(value))
    }

    fn store(&self, secret: &str, keychain_error: String) -> Result<SecretReply, String> {
        let vault = match (self.vault)() {
            Ok(vault) => vault,
            Err(error) if keychain_error.is_empty() => return Err(error),
            Err(error) => return Err(format!("{keychain_error}; {error}")),
        };
        match vault.credential_store(self.service, self.family, &self.reference, secret) {
            Ok(()) => Ok(SecretReply::Stored),
            Err(error) if keychain_error.is_empty() => Err(vault_error(error)),
            Err(error) => Err(format!("{keychain_error}; {}", vault_error(error))),
        }
    }
}

/// Map an allowlisted keychain slot to its encrypted fallback Vault reference.
/// The record id is derived from the slot coordinates and family so the same
/// slot always maps to the same record without exposing the slot in an id.
fn legacy_reference(service: &str, provider: &str, bot: Option<&str>, family: &str) -> String {
    let input = format!("{service}\0{provider}\0{}\0{family}", bot.unwrap_or(""));
    let digest = crate::sha256::sha256_hex(input.as_bytes());
    format!("vault:user/fallback-{}", &digest[..24])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_references_are_stable_and_do_not_embed_slot_names() {
        let first = legacy_reference("hutch", "openai", None, "provider_key");
        let second = legacy_reference("hutch", "openai", None, "provider_key");
        assert_eq!(first, second);
        assert!(first.starts_with("vault:user/fallback-"));
        assert!(!first.contains("openai"));
        assert_ne!(
            first,
            legacy_reference("hutch", "openai", Some("bot1"), "provider_key")
        );
        assert_ne!(
            first,
            legacy_reference("hutch", "openai", None, "mcp_credential")
        );
    }
}
