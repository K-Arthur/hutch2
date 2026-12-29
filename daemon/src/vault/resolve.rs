//! Vault resolution, credential-allowlist integration, verification and audit
//! viewing.

use crate::json::Json;

use super::access::{self, Principal, SecretAction};
use super::error::VaultError;
use super::record::{Owner, SecretKind};
use super::secret_ref::parse_vault_reference;
use super::{Vault, require_ring, store};

impl Vault {
    /// Resolve one vault reference for a principal. Bot and agent principals
    /// must present a live capability naming the exact reference; the record
    /// owner must match the reference; revoked and expired records fail; every
    /// denial and every successful resolution is audited without the value.
    pub fn resolve_value(
        &self,
        principal: &Principal,
        reference: &str,
        capability_id: Option<&str>,
        purpose: &str,
    ) -> Result<String, VaultError> {
        self.resolve_inner(principal, reference, capability_id, purpose, None)
    }

    /// Credential-allowlist integration: a named daemon service resolves only
    /// records whose kind is assigned to that service, and the operation's
    /// expected kind must match the stored record.
    pub fn resolve_service(
        &self,
        service: &str,
        family: &str,
        reference: &str,
        purpose: &str,
    ) -> Result<String, VaultError> {
        let expected = super::service_ops::expected_kind(service, family)?;
        let principal = Principal::Service(service.to_string());
        self.resolve_inner(&principal, reference, None, purpose, Some(expected))
    }

    /// Decrypt every record (discarding values) to prove the key ring opens the
    /// whole store and every envelope authenticates.
    pub fn verify(&self, principal: &Principal) -> Result<Json, VaultError> {
        if !matches!(principal, Principal::User) {
            return Err(VaultError::AccessDenied(
                "only the local operator may verify the vault".to_string(),
            ));
        }
        let _op = self.lock_ops();
        let _store = store::StoreLock::acquire(&self.app_data)?;
        let keys = self.lock_keys();
        let ring = require_ring(&keys)?;
        let records = store::load(&self.store_path)?;
        let now = super::now_unix();
        let mut ok = 0usize;
        let mut revoked = 0usize;
        let mut expired = 0usize;
        for record in &records {
            if record.revoked {
                revoked += 1;
            }
            if super::service_ops::is_expired(record.expires_at, now) {
                expired += 1;
            }
            verify_record(ring, record).inspect_err(|error| {
                let _ = self.audit(
                    ring,
                    "verify",
                    &principal.actor(),
                    &record.id,
                    None,
                    "error",
                    Some(error.code()),
                );
            })?;
            ok += 1;
        }
        self.audit(
            ring,
            "verify",
            &principal.actor(),
            "*",
            None,
            "ok",
            Some(&format!("checked={ok}")),
        )?;
        let active_key_id = ring.active_id().to_string();
        Ok(Json::object(vec![
            ("checked", Json::from(records.len())),
            ("ok", Json::from(ok)),
            ("revoked", Json::from(revoked)),
            ("expired", Json::from(expired)),
            ("active_key_id", Json::string(active_key_id)),
        ]))
    }

    pub fn audit_view(&self, principal: &Principal) -> Result<Json, VaultError> {
        if !matches!(principal, Principal::User) {
            return Err(VaultError::AccessDenied(
                "only the local operator may view the vault audit log".to_string(),
            ));
        }
        let _op = self.lock_ops();
        let keys = self.lock_keys();
        let ring = require_ring(&keys)?;
        let entries = super::audit::load_verified(&self.audit_path, ring)?;
        Ok(super::audit::entries_view(&entries))
    }

    fn resolve_inner(
        &self,
        principal: &Principal,
        reference: &str,
        capability_id: Option<&str>,
        purpose: &str,
        expected: Option<SecretKind>,
    ) -> Result<String, VaultError> {
        let (reference_owner, id) = parse_vault_reference(reference)?;
        let _op = self.lock_ops();
        let _store = store::StoreLock::acquire(&self.app_data)?;
        let keys = self.lock_keys();
        let ring = require_ring(&keys)?;
        let records = store::load(&self.store_path)?;
        let Some(record) = records.iter().find(|record| record.id == id) else {
            audit_denied(self, ring, principal, &id, None, "not_found");
            return Err(VaultError::NotFound("vault record not found".to_string()));
        };
        check_resolution(
            self,
            ring,
            principal,
            reference,
            capability_id,
            record,
            &reference_owner,
            expected,
        )?;
        let value = decrypt_record(ring, record).inspect_err(|error| {
            audit_denied(
                self,
                ring,
                principal,
                &record.id,
                Some(record.revision),
                error.code(),
            );
        })?;
        self.audit(
            ring,
            "resolve",
            &principal.actor(),
            &record.id,
            Some(record.revision),
            "ok",
            Some(&format!("purpose={purpose}")),
        )?;
        Ok(value)
    }
}

#[allow(clippy::too_many_arguments)]
fn check_resolution(
    vault: &Vault,
    ring: &super::key::KeyRing,
    principal: &Principal,
    reference: &str,
    capability_id: Option<&str>,
    record: &super::record::SecretRecord,
    expected_owner: &Owner,
    expected: Option<SecretKind>,
) -> Result<(), VaultError> {
    let deny = |reason: &str| -> Result<(), VaultError> {
        audit_denied(
            vault,
            ring,
            principal,
            &record.id,
            Some(record.revision),
            reason,
        );
        Err(VaultError::AccessDenied(format!(
            "vault resolution denied: {reason}"
        )))
    };
    if record.owner != *expected_owner {
        return deny("owner_mismatch");
    }
    if expected.is_some_and(|kind| record.kind != kind) {
        return deny("kind_mismatch");
    }
    let allowed = capability_ok(vault, principal, reference, capability_id);
    if let Err(error) = access::authorize(principal, SecretAction::Resolve, record, allowed) {
        audit_denied(
            vault,
            ring,
            principal,
            &record.id,
            Some(record.revision),
            error.code(),
        );
        return Err(error);
    }
    if record.revoked {
        return deny("revoked");
    }
    if super::service_ops::is_expired(record.expires_at, super::now_unix()) {
        return deny("expired");
    }
    Ok(())
}

fn audit_denied(
    vault: &Vault,
    ring: &super::key::KeyRing,
    principal: &Principal,
    record: &str,
    revision: Option<u64>,
    reason: &str,
) {
    let _ = vault.audit(
        ring,
        "resolve",
        &principal.actor(),
        record,
        revision,
        "denied",
        Some(reason),
    );
}

fn capability_ok(
    vault: &Vault,
    principal: &Principal,
    reference: &str,
    capability_id: Option<&str>,
) -> bool {
    match principal {
        Principal::Bot(_) | Principal::Agent { .. } => capability_id.is_some_and(|capability| {
            vault
                .capabilities
                .authorize(capability, principal, reference, super::now_unix())
        }),
        _ => true,
    }
}

fn decrypt_record(
    ring: &super::key::KeyRing,
    record: &super::record::SecretRecord,
) -> Result<String, VaultError> {
    let key = ring.get(&record.envelope.key_id).ok_or_else(|| {
        VaultError::KeyUnavailable(format!(
            "vault record {} is sealed with key {} which is not in the key ring",
            record.id, record.envelope.key_id
        ))
    })?;
    let plaintext = super::crypto::open(
        key.bytes(),
        &record.envelope.key_id,
        &record.envelope,
        &record.binding(),
    )?;
    String::from_utf8(plaintext)
        .map_err(|_| VaultError::Invalid("the vault secret is not valid UTF-8".to_string()))
}

fn verify_record(
    ring: &super::key::KeyRing,
    record: &super::record::SecretRecord,
) -> Result<(), VaultError> {
    let _ = decrypt_record(ring, record)?;
    Ok(())
}
