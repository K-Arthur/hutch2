//! Credential-allowlist service operations on the Vault store.

use super::access::{self, Principal, SecretAction};
use super::error::VaultError;
use super::record::{Owner, SecretKind};
use super::secret_ref::parse_vault_reference;
use super::{Vault, require_ring, store};

impl Vault {
    pub fn credential_present(
        &self,
        service: &str,
        family: &str,
        reference: &str,
    ) -> Result<bool, VaultError> {
        let expected = expected_kind(service, family)?;
        let (reference_owner, id) = parse_vault_reference(reference)?;
        let _op = self.lock_ops();
        let records = store::load(&self.store_path)?;
        let Some(record) = records.iter().find(|record| record.id == id) else {
            return Ok(false);
        };
        if record.owner != reference_owner {
            return Err(VaultError::AccessDenied(
                "the vault reference owner does not match the record owner".to_string(),
            ));
        }
        if record.kind != expected {
            return Err(VaultError::AccessDenied(
                "the vault record kind does not match the credential operation".to_string(),
            ));
        }
        let principal = Principal::Service(service.to_string());
        access::authorize(&principal, SecretAction::Present, record, false)?;
        Ok(!record.revoked && !is_expired(record.expires_at, super::now_unix()))
    }

    /// Store or replace a credential through the allowlisted seam. The caller
    /// has already validated the operation and slot family.
    pub fn credential_store(
        &self,
        service: &str,
        family: &str,
        reference: &str,
        secret: &str,
    ) -> Result<(), VaultError> {
        let expected = expected_kind(service, family)?;
        let (owner, id) = parse_vault_reference(reference)?;
        super::record::validate_secret(secret)?;
        let principal = Principal::Service(service.to_string());
        let _op = self.lock_ops();
        let _store = store::StoreLock::acquire(&self.app_data)?;
        let keys = self.lock_keys();
        let ring = require_ring(&keys)?;
        let mut records = store::load(&self.store_path)?;
        let now = super::now_unix();
        let existing = records.iter().position(|record| record.id == id);
        match existing {
            Some(index) => {
                let mut record = records[index].clone();
                ensure_owner_kind(&record, &owner, expected)?;
                access::authorize(&principal, SecretAction::Update, &record, false)?;
                record.revision += 1;
                record.envelope = seal_with(ring, &record.binding(), secret)?;
                record.updated_at = now;
                records[index] = record.clone();
                store::save(&self.store_path, &records)?;
                self.audit(
                    ring,
                    "update",
                    &principal.actor(),
                    &record.id,
                    Some(record.revision),
                    "ok",
                    None,
                )
            }
            None => {
                access::authorize_new(&principal, expected, &owner, &[])?;
                let binding = super::crypto::binding(&id, &owner.as_str(), expected.as_str(), 1);
                let envelope = seal_with(ring, &binding, secret)?;
                records.push(new_record(id.clone(), owner, expected, envelope, now));
                store::save(&self.store_path, &records)?;
                self.audit(ring, "create", &principal.actor(), &id, Some(1), "ok", None)
            }
        }
    }

    pub fn credential_remove(
        &self,
        service: &str,
        family: &str,
        reference: &str,
    ) -> Result<bool, VaultError> {
        let expected = expected_kind(service, family)?;
        let (owner, id) = parse_vault_reference(reference)?;
        let principal = Principal::Service(service.to_string());
        let _op = self.lock_ops();
        let _store = store::StoreLock::acquire(&self.app_data)?;
        let keys = self.lock_keys();
        let ring = require_ring(&keys)?;
        let mut records = store::load(&self.store_path)?;
        let Some(index) = records.iter().position(|record| record.id == id) else {
            return Ok(false);
        };
        let record = records[index].clone();
        ensure_owner_kind(&record, &owner, expected)?;
        access::authorize(&principal, SecretAction::Delete, &record, false)?;
        records.remove(index);
        store::save(&self.store_path, &records)?;
        self.audit(
            ring,
            "delete",
            &principal.actor(),
            &record.id,
            Some(record.revision),
            "ok",
            None,
        )?;
        Ok(true)
    }
}

fn seal_with(
    ring: &super::key::KeyRing,
    binding: &str,
    secret: &str,
) -> Result<super::crypto::Envelope, VaultError> {
    let active = ring.active().ok_or_else(|| {
        VaultError::KeyUnavailable("the vault has no active master key".to_string())
    })?;
    super::crypto::seal(active.bytes(), active.id(), binding, secret.as_bytes())
}

fn new_record(
    id: String,
    owner: Owner,
    kind: SecretKind,
    envelope: super::crypto::Envelope,
    now: u64,
) -> super::record::SecretRecord {
    super::record::SecretRecord {
        label: id.clone(),
        id,
        owner,
        kind,
        grants: Vec::new(),
        revoked: false,
        expires_at: None,
        created_at: now,
        updated_at: now,
        revision: 1,
        envelope,
    }
}

pub(super) fn expected_kind(service: &str, family: &str) -> Result<SecretKind, VaultError> {
    let kind = SecretKind::from_family(family)
        .ok_or_else(|| VaultError::Invalid(format!("unknown credential family {family}")))?;
    if kind.service() != Some(service) {
        return Err(VaultError::Invalid(format!(
            "credential family {family} does not belong to service {service}"
        )));
    }
    Ok(kind)
}

fn ensure_owner_kind(
    record: &super::record::SecretRecord,
    owner: &Owner,
    kind: SecretKind,
) -> Result<(), VaultError> {
    if record.owner != *owner {
        return Err(VaultError::AccessDenied(
            "vault reference owner does not match the record owner".to_string(),
        ));
    }
    if record.kind != kind {
        return Err(VaultError::AccessDenied(
            "vault record kind does not match the credential operation".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn is_expired(expires_at: Option<u64>, now: u64) -> bool {
    expires_at.is_some_and(|expires_at| expires_at <= now)
}
