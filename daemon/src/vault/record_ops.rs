//! Vault record administration: create, update, delete and revoke.

use crate::json::Json;

use super::access::{self, Principal, SecretAction};
use super::error::VaultError;
use super::record::{self, Owner, SecretKind, SecretRecord, validate_label, validate_secret};
use super::{Vault, require_ring, store};

pub struct CreateInput {
    pub id: String,
    pub owner: Owner,
    pub label: Option<String>,
    pub kind: SecretKind,
    pub grants: Vec<GrantInput>,
    pub value: String,
    pub expires_at: Option<u64>,
}

pub type GrantInput = super::record::Grant;

pub enum ExpiryUpdate {
    Keep,
    Clear,
    Set(u64),
}

pub struct UpdateInput {
    pub label: Option<String>,
    pub value: Option<String>,
    pub grants: Option<Vec<GrantInput>>,
    pub expires_at: ExpiryUpdate,
}

impl Vault {
    pub fn create(&self, principal: &Principal, input: CreateInput) -> Result<Json, VaultError> {
        record::validate_id(&input.id)?;
        let label = input.label.unwrap_or_else(|| input.id.clone());
        validate_label(&label)?;
        let grants = record::validate_grants(&input.grants)?;
        validate_secret(&input.value)?;
        access::authorize_new(principal, input.kind, &input.owner, &grants)?;
        let _op = self.lock_ops();
        let _store = store::StoreLock::acquire(&self.app_data)?;
        let keys = self.lock_keys();
        let ring = require_ring(&keys)?;
        let mut records = store::load(&self.store_path)?;
        if records.iter().any(|record| record.id == input.id) {
            return Err(VaultError::Conflict(
                "a vault record with this id already exists".to_string(),
            ));
        }
        let now = super::now_unix();
        let record = sealed_record(
            ring,
            NewRecord {
                id: input.id.clone(),
                owner: input.owner,
                label,
                kind: input.kind,
                grants,
                value: &input.value,
                expires_at: input.expires_at,
                created_at: now,
                updated_at: now,
                revision: 1,
            },
        )?;
        records.push(record.clone());
        store::save(&self.store_path, &records)?;
        self.audit(
            ring,
            "create",
            &principal.actor(),
            &record.id,
            Some(record.revision),
            "ok",
            Some(&format!(
                "kind={} owner={}",
                record.kind.as_str(),
                record.owner.as_str()
            )),
        )?;
        Ok(record.view())
    }

    pub fn update(
        &self,
        principal: &Principal,
        id: &str,
        input: UpdateInput,
    ) -> Result<Json, VaultError> {
        record::validate_id(id)?;
        if let Some(label) = &input.label {
            validate_label(label)?;
        }
        if let Some(value) = &input.value {
            validate_secret(value)?;
        }
        let grants = match input.grants.as_ref() {
            Some(grants) => Some(record::validate_grants(grants)?),
            None => None,
        };
        let _op = self.lock_ops();
        let _store = store::StoreLock::acquire(&self.app_data)?;
        let keys = self.lock_keys();
        let ring = require_ring(&keys)?;
        let mut records = store::load(&self.store_path)?;
        let index = records
            .iter()
            .position(|record| record.id == id)
            .ok_or_else(|| VaultError::NotFound("vault record not found".to_string()))?;
        let mut record = records[index].clone();
        access::authorize(principal, SecretAction::Update, &record, false)?;
        apply_update(ring, &mut record, &input, grants)?;
        let now = super::now_unix();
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
        )?;
        Ok(record.view())
    }

    pub fn delete(&self, principal: &Principal, id: &str) -> Result<Json, VaultError> {
        record::validate_id(id)?;
        let _op = self.lock_ops();
        let _store = store::StoreLock::acquire(&self.app_data)?;
        let keys = self.lock_keys();
        let ring = require_ring(&keys)?;
        let mut records = store::load(&self.store_path)?;
        let index = records
            .iter()
            .position(|record| record.id == id)
            .ok_or_else(|| VaultError::NotFound("vault record not found".to_string()))?;
        let record = records[index].clone();
        access::authorize(principal, SecretAction::Delete, &record, false)?;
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
        Ok(Json::object(vec![
            ("deleted", Json::from(true)),
            ("id", Json::string(record.id)),
        ]))
    }

    pub fn revoke(&self, principal: &Principal, id: &str) -> Result<Json, VaultError> {
        record::validate_id(id)?;
        let _op = self.lock_ops();
        let _store = store::StoreLock::acquire(&self.app_data)?;
        let keys = self.lock_keys();
        let ring = require_ring(&keys)?;
        let mut records = store::load(&self.store_path)?;
        let index = records
            .iter()
            .position(|record| record.id == id)
            .ok_or_else(|| VaultError::NotFound("vault record not found".to_string()))?;
        let mut record = records[index].clone();
        access::authorize(principal, SecretAction::Revoke, &record, false)?;
        if !record.revoked {
            record.revoked = true;
            record.updated_at = super::now_unix();
            records[index] = record.clone();
            store::save(&self.store_path, &records)?;
            self.audit(
                ring,
                "revoke",
                &principal.actor(),
                &record.id,
                Some(record.revision),
                "ok",
                None,
            )?;
        }
        Ok(record.view())
    }
}

struct NewRecord<'a> {
    id: String,
    owner: Owner,
    label: String,
    kind: SecretKind,
    grants: Vec<record::Grant>,
    value: &'a str,
    expires_at: Option<u64>,
    created_at: u64,
    updated_at: u64,
    revision: u64,
}

fn sealed_record(
    ring: &super::key::KeyRing,
    input: NewRecord<'_>,
) -> Result<SecretRecord, VaultError> {
    let active = ring.active().ok_or_else(|| {
        VaultError::KeyUnavailable("the vault has no active master key".to_string())
    })?;
    let binding = super::crypto::binding(
        &input.id,
        &input.owner.as_str(),
        input.kind.as_str(),
        input.revision,
    );
    let envelope = super::crypto::seal(
        active.bytes(),
        active.id(),
        &binding,
        input.value.as_bytes(),
    )?;
    Ok(SecretRecord {
        id: input.id,
        owner: input.owner,
        label: input.label,
        kind: input.kind,
        grants: input.grants,
        revoked: false,
        expires_at: input.expires_at,
        created_at: input.created_at,
        updated_at: input.updated_at,
        revision: input.revision,
        envelope,
    })
}

fn apply_update(
    ring: &super::key::KeyRing,
    record: &mut SecretRecord,
    input: &UpdateInput,
    grants: Option<Vec<record::Grant>>,
) -> Result<(), VaultError> {
    if let Some(label) = &input.label {
        record.label = label.trim().to_string();
    }
    if let Some(grants) = grants {
        record.grants = grants;
    }
    match &input.expires_at {
        ExpiryUpdate::Keep => {}
        ExpiryUpdate::Clear => record.expires_at = None,
        ExpiryUpdate::Set(expires_at) => record.expires_at = Some(*expires_at),
    }
    if let Some(value) = &input.value {
        record.revision += 1;
        let active = ring.active().ok_or_else(|| {
            VaultError::KeyUnavailable("the vault has no active master key".to_string())
        })?;
        record.envelope = super::crypto::seal(
            active.bytes(),
            active.id(),
            &record.binding(),
            value.as_bytes(),
        )?;
    }
    Ok(())
}
