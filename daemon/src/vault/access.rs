//! Server-enforced Vault permissions. The local operator owns the vault; a bot
//! may resolve only its own or explicitly granted records with a live
//! capability; an agent run may resolve only through a capability bound to
//! that run; a named internal service may resolve/create/update only the
//! record kinds assigned to it. Metadata access does not imply plaintext.

use super::error::VaultError;
use super::record::{Grant, Owner, SecretKind, SecretRecord};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Principal {
    User,
    Bot(String),
    Agent { run_id: String, bot_id: String },
    Service(String),
}

impl Principal {
    pub fn actor(&self) -> String {
        match self {
            Self::User => "user".to_string(),
            Self::Bot(id) => format!("bot:{id}"),
            Self::Agent { run_id, bot_id } => format!("agent:{run_id}@{bot_id}"),
            Self::Service(name) => format!("service:{name}"),
        }
    }

    pub fn bot_id(&self) -> Option<&str> {
        match self {
            Self::Bot(id) => Some(id),
            Self::Agent { bot_id, .. } => Some(bot_id),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretAction {
    ViewMetadata,
    Resolve,
    Present,
    Create,
    Update,
    Delete,
    Revoke,
    Rotate,
    Verify,
}

impl SecretAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ViewMetadata => "view_metadata",
            Self::Resolve => "resolve",
            Self::Present => "present",
            Self::Create => "create",
            Self::Update => "update",
            Self::Delete => "delete",
            Self::Revoke => "revoke",
            Self::Rotate => "rotate",
            Self::Verify => "verify",
        }
    }
}

/// True when this principal may list or inspect records without a capability.
pub fn can_list_metadata(principal: &Principal) -> bool {
    matches!(principal, Principal::User)
}

/// Coarse authorization for creating a new record before it has an envelope.
pub fn authorize_new(
    principal: &Principal,
    kind: SecretKind,
    owner: &Owner,
    grants: &[Grant],
) -> Result<(), VaultError> {
    match principal {
        Principal::User => Ok(()),
        Principal::Service(name) => {
            let owns_kind = kind.service() == Some(name.as_str());
            let explicit_grant = grants
                .iter()
                .any(|grant| matches!(grant, Grant::Service(service) if service == name));
            if owns_kind || explicit_grant {
                Ok(())
            } else {
                Err(VaultError::AccessDenied(format!(
                    "service {name} cannot create a vault record of kind {}",
                    kind.as_str()
                )))
            }
        }
        Principal::Bot(bot) | Principal::Agent { bot_id: bot, .. } => {
            let _ = owner;
            Err(VaultError::AccessDenied(format!(
                "bot {bot} cannot create vault records"
            )))
        }
    }
}

/// Coarse authorization for one action on one record. Fine-grained capability
/// matching (expiry, revocation, allowed reference, bound run) is checked by
/// the caller through `capability_ok` before this runs for Bot/Agent.
pub fn authorize(
    principal: &Principal,
    action: SecretAction,
    record: &SecretRecord,
    capability_ok: bool,
) -> Result<(), VaultError> {
    match principal {
        Principal::User => Ok(()),
        Principal::Service(name) => authorize_service(name, action, record),
        Principal::Bot(bot) => authorize_bot(bot, action, record, capability_ok),
        Principal::Agent { bot_id, .. } => authorize_bot(bot_id, action, record, capability_ok),
    }
}

fn authorize_service(
    service: &str,
    action: SecretAction,
    record: &SecretRecord,
) -> Result<(), VaultError> {
    let owns_kind = record.kind.service() == Some(service);
    let explicit_grant = record
        .grants
        .iter()
        .any(|grant| matches!(grant, Grant::Service(name) if name == service));
    match action {
        SecretAction::Resolve | SecretAction::Present => {
            if owns_kind || explicit_grant {
                Ok(())
            } else {
                Err(VaultError::AccessDenied(format!(
                    "service {service} is not permitted to resolve record {}",
                    record.id
                )))
            }
        }
        SecretAction::Create | SecretAction::Update | SecretAction::Delete => {
            if owns_kind {
                Ok(())
            } else {
                Err(VaultError::AccessDenied(format!(
                    "service {service} cannot modify record {} of a different kind",
                    record.id
                )))
            }
        }
        SecretAction::ViewMetadata
        | SecretAction::Revoke
        | SecretAction::Rotate
        | SecretAction::Verify => Err(VaultError::AccessDenied(format!(
            "service {service} is not permitted to {} record {}",
            action.as_str(),
            record.id
        ))),
    }
}

fn authorize_bot(
    bot_id: &str,
    action: SecretAction,
    record: &SecretRecord,
    capability_ok: bool,
) -> Result<(), VaultError> {
    if action != SecretAction::Resolve {
        return Err(VaultError::AccessDenied(format!(
            "bot {bot_id} is not permitted to {} vault records",
            action.as_str()
        )));
    }
    let owns_or_shared = record.owner == Owner::Bot(bot_id.to_string())
        || record
            .grants
            .iter()
            .any(|grant| matches!(grant, Grant::Bot(id) if id == bot_id));
    if !owns_or_shared {
        return Err(VaultError::AccessDenied(format!(
            "record {} is not owned by or shared with bot {bot_id}",
            record.id
        )));
    }
    if !capability_ok {
        return Err(VaultError::AccessDenied(format!(
            "bot {bot_id} needs a live capability to resolve record {}",
            record.id
        )));
    }
    Ok(())
}
