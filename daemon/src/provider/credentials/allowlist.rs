//! The daemon's secret operation allowlist.
//!
//! Every call the daemon can make to secret storage is one of the named
//! operations below. A request is constructed only through `SecretRequest::new`,
//! which refuses an operation that is not listed, an action that does not match
//! the listed operation, a secret supplied to a read or delete, or a reference
//! outside the slot family that operation serves. The backend never sees a raw
//! caller-supplied reference that has not passed this gate.

/// What one allowlisted secret operation does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretAction {
    /// Read a secret value.
    Resolve,
    /// Write a secret value.
    Store,
    /// Remove a secret slot.
    Remove,
    /// Check whether a slot holds a value without reading it.
    Present,
}

/// The outcome of one executed secret operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SecretReply {
    Value(String),
    Stored,
    Removed(bool),
    Present(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlotFamily {
    ProviderKey,
    PlanKey,
    ChatGptTokens,
    FcmCredential,
    ChannelCredential,
    PlatformTokens,
    VideoGenKey,
    McpCredential,
    PublisherKey,
    MailCredential,
}

impl SlotFamily {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::ProviderKey => "provider_key",
            Self::PlanKey => "plan_key",
            Self::ChatGptTokens => "chatgpt_tokens",
            Self::FcmCredential => "fcm_credential",
            Self::ChannelCredential => "channel_credential",
            Self::PlatformTokens => "platform_tokens",
            Self::VideoGenKey => "videogen_key",
            Self::McpCredential => "mcp_credential",
            Self::PublisherKey => "publisher_key",
            Self::MailCredential => "mail_credential",
        }
    }
}

mod slots;
pub(crate) use slots::SecretSlot;
use slots::validate_reference;

#[derive(Clone, Copy, Debug)]
struct OperationSpec {
    name: &'static str,
    action: SecretAction,
    family: SlotFamily,
}

const fn op(name: &'static str, action: SecretAction, family: SlotFamily) -> OperationSpec {
    OperationSpec {
        name,
        action,
        family,
    }
}

const OPERATIONS: [OperationSpec; 32] = [
    op(
        "provider_key.resolve",
        SecretAction::Resolve,
        SlotFamily::ProviderKey,
    ),
    op(
        "provider_key.store",
        SecretAction::Store,
        SlotFamily::ProviderKey,
    ),
    op(
        "provider_key.remove",
        SecretAction::Remove,
        SlotFamily::ProviderKey,
    ),
    op(
        "provider_key.present",
        SecretAction::Present,
        SlotFamily::ProviderKey,
    ),
    op(
        "plan_key.resolve",
        SecretAction::Resolve,
        SlotFamily::PlanKey,
    ),
    op("plan_key.store", SecretAction::Store, SlotFamily::PlanKey),
    op("plan_key.remove", SecretAction::Remove, SlotFamily::PlanKey),
    op(
        "chatgpt_tokens.resolve",
        SecretAction::Resolve,
        SlotFamily::ChatGptTokens,
    ),
    op(
        "chatgpt_tokens.store",
        SecretAction::Store,
        SlotFamily::ChatGptTokens,
    ),
    op(
        "chatgpt_tokens.remove",
        SecretAction::Remove,
        SlotFamily::ChatGptTokens,
    ),
    op(
        "fcm_credential.resolve",
        SecretAction::Resolve,
        SlotFamily::FcmCredential,
    ),
    op(
        "channel_credential.resolve",
        SecretAction::Resolve,
        SlotFamily::ChannelCredential,
    ),
    op(
        "channel_credential.remove",
        SecretAction::Remove,
        SlotFamily::ChannelCredential,
    ),
    op(
        "platform_tokens.resolve",
        SecretAction::Resolve,
        SlotFamily::PlatformTokens,
    ),
    op(
        "platform_tokens.store",
        SecretAction::Store,
        SlotFamily::PlatformTokens,
    ),
    op(
        "platform_tokens.remove",
        SecretAction::Remove,
        SlotFamily::PlatformTokens,
    ),
    op(
        "platform_tokens.present",
        SecretAction::Present,
        SlotFamily::PlatformTokens,
    ),
    op(
        "videogen_key.resolve",
        SecretAction::Resolve,
        SlotFamily::VideoGenKey,
    ),
    op(
        "videogen_key.store",
        SecretAction::Store,
        SlotFamily::VideoGenKey,
    ),
    op(
        "videogen_key.remove",
        SecretAction::Remove,
        SlotFamily::VideoGenKey,
    ),
    op(
        "videogen_key.present",
        SecretAction::Present,
        SlotFamily::VideoGenKey,
    ),
    op(
        "mcp_credential.resolve",
        SecretAction::Resolve,
        SlotFamily::McpCredential,
    ),
    op(
        "mcp_credential.store",
        SecretAction::Store,
        SlotFamily::McpCredential,
    ),
    op(
        "mcp_credential.remove",
        SecretAction::Remove,
        SlotFamily::McpCredential,
    ),
    op(
        "mcp_credential.present",
        SecretAction::Present,
        SlotFamily::McpCredential,
    ),
    op(
        "publisher_key.resolve",
        SecretAction::Resolve,
        SlotFamily::PublisherKey,
    ),
    op(
        "publisher_key.store",
        SecretAction::Store,
        SlotFamily::PublisherKey,
    ),
    op(
        "publisher_key.present",
        SecretAction::Present,
        SlotFamily::PublisherKey,
    ),
    op(
        "mail_credential.resolve",
        SecretAction::Resolve,
        SlotFamily::MailCredential,
    ),
    op(
        "mail_credential.store",
        SecretAction::Store,
        SlotFamily::MailCredential,
    ),
    op(
        "mail_credential.remove",
        SecretAction::Remove,
        SlotFamily::MailCredential,
    ),
    op(
        "mail_credential.present",
        SecretAction::Present,
        SlotFamily::MailCredential,
    ),
];

/// The names of every operation the daemon may ask secret storage to perform.
pub fn allowlist_operations() -> Vec<&'static str> {
    OPERATIONS.iter().map(|spec| spec.name).collect()
}

fn find_operation(name: &str) -> Option<&'static OperationSpec> {
    OPERATIONS.iter().find(|spec| spec.name == name)
}

/// One validated secret operation request. Constructing it applies the
/// allowlist; the fields are private so an unchecked request cannot be made.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretRequest {
    operation: &'static str,
    action: SecretAction,
    family: &'static str,
    slot: SecretSlot,
    reference: String,
    secret: Option<String>,
}

impl std::fmt::Debug for SecretRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SecretRequest")
            .field("operation", &self.operation)
            .field("action", &self.action)
            .field("reference", &self.reference)
            .field(
                "secret",
                &self.secret.as_ref().map(|_| "<redacted>".to_string()),
            )
            .finish()
    }
}

impl SecretRequest {
    /// Validate an operation name, its reference and its optional secret. Any
    /// operation not on the allowlist, any action mismatch and any reference
    /// outside the operation's slot family is refused before a backend runs.
    pub fn new(operation: &str, reference: &str, secret: Option<&str>) -> Result<Self, String> {
        let spec = find_operation(operation)
            .ok_or_else(|| format!("secret operation {operation} is not on the allowlist"))?;
        validate_secret(spec, secret)?;
        let slot = validate_reference(spec.family, reference).map_err(|reason| {
            format!("secret operation {operation} refused reference {reference}: {reason}")
        })?;
        Ok(Self {
            operation: spec.name,
            action: spec.action,
            family: spec.family.as_str(),
            reference: slot.reference(),
            slot,
            secret: secret.map(str::to_string),
        })
    }

    /// The allowlisted operation name.
    pub fn operation(&self) -> &'static str {
        self.operation
    }

    /// The action the operation performs.
    pub fn action(&self) -> SecretAction {
        self.action
    }

    /// The canonical reference after slot validation.
    pub fn reference(&self) -> &str {
        &self.reference
    }

    /// The secret for a store operation; never present on other actions.
    pub fn secret(&self) -> Option<&str> {
        self.secret.as_deref()
    }

    pub(crate) fn slot(&self) -> &SecretSlot {
        &self.slot
    }

    pub(crate) fn family(&self) -> &'static str {
        self.family
    }
}

fn validate_secret(spec: &OperationSpec, secret: Option<&str>) -> Result<(), String> {
    if spec.action == SecretAction::Store {
        return match secret {
            Some(value) if !value.is_empty() => Ok(()),
            Some(_) => Err(format!(
                "secret operation {} refuses an empty secret",
                spec.name
            )),
            None => Err(format!("secret operation {} requires a secret", spec.name)),
        };
    }
    if secret.is_some() {
        return Err(format!(
            "secret operation {} does not take a secret",
            spec.name
        ));
    }
    Ok(())
}
