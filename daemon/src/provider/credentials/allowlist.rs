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
}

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

const OPERATIONS: [OperationSpec; 13] = [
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
];

/// The names of every operation the daemon may ask secret storage to perform.
pub fn allowlist_operations() -> Vec<&'static str> {
    OPERATIONS.iter().map(|spec| spec.name).collect()
}

fn find_operation(name: &str) -> Option<&'static OperationSpec> {
    OPERATIONS.iter().find(|spec| spec.name == name)
}

/// A minimal, parsed reference: an environment variable or a keychain slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SecretSlot {
    Env {
        name: String,
    },
    Keychain {
        service: String,
        provider: String,
        bot: Option<String>,
    },
}

impl SecretSlot {
    pub(crate) fn reference(&self) -> String {
        match self {
            Self::Env { name } => format!("env:{name}"),
            Self::Keychain {
                service,
                provider,
                bot,
            } => match bot {
                Some(bot) => format!("keychain:{service}/{provider}/{bot}"),
                None => format!("keychain:{service}/{provider}"),
            },
        }
    }
}

/// One validated secret operation request. Constructing it applies the
/// allowlist; the fields are private so an unchecked request cannot be made.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretRequest {
    operation: &'static str,
    action: SecretAction,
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

fn validate_reference(family: SlotFamily, reference: &str) -> Result<SecretSlot, String> {
    if let Some(name) = reference.strip_prefix("env:") {
        if !family_allows_env(family) {
            return Err("this operation accepts keychain references only".to_string());
        }
        validate_env_name(name)?;
        return Ok(SecretSlot::Env {
            name: name.to_string(),
        });
    }
    let rest = reference.strip_prefix("keychain:").ok_or_else(|| {
        "the reference must be env:<NAME> or keychain:<service>/<provider>[/<slot>]".to_string()
    })?;
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() < 2 || parts.len() > 3 || parts.iter().any(|part| part.is_empty()) {
        return Err(
            "the keychain reference needs a service, a provider and at most one slot".to_string(),
        );
    }
    if !is_hutch_service(parts[0]) {
        return Err(format!(
            "keychain service {} is not Hutch's configured service",
            parts[0]
        ));
    }
    let provider = parts[1];
    let bot = parts.get(2).map(|value| (*value).to_string());
    validate_family_slot(family, provider, bot.as_deref())?;
    Ok(SecretSlot::Keychain {
        service: parts[0].to_string(),
        provider: provider.to_string(),
        bot,
    })
}

fn family_allows_env(family: SlotFamily) -> bool {
    matches!(
        family,
        SlotFamily::ProviderKey | SlotFamily::FcmCredential | SlotFamily::ChannelCredential
    )
}

fn validate_family_slot(
    family: SlotFamily,
    provider: &str,
    slot: Option<&str>,
) -> Result<(), String> {
    validate_segment("provider", provider)?;
    if let Some(slot) = slot {
        validate_segment("slot", slot)?;
    }
    match family {
        SlotFamily::ProviderKey => {
            if is_reserved_provider(provider) {
                return Err(format!(
                    "provider slot {provider} belongs to another secret family"
                ));
            }
            Ok(())
        }
        SlotFamily::PlanKey => {
            if slot.is_some() || !is_plan_provider(provider) {
                return Err(
                    "only the OpenCode Go and Command Code plan key slots are allowed".to_string(),
                );
            }
            Ok(())
        }
        SlotFamily::ChatGptTokens => {
            if provider != "chatgpt" || slot.is_some() {
                return Err("only the ChatGPT token slot is allowed".to_string());
            }
            Ok(())
        }
        SlotFamily::FcmCredential => {
            if provider != "fcm" || slot.is_some() {
                return Err("only the FCM credential slot is allowed".to_string());
            }
            Ok(())
        }
        SlotFamily::ChannelCredential => {
            if !matches!(provider, "telegram" | "email") {
                return Err(
                    "only telegram and email channel credential slots are allowed".to_string(),
                );
            }
            Ok(())
        }
    }
}

fn is_hutch_service(service: &str) -> bool {
    service == "hutch" || service == crate::setup::catalog::keychain_service()
}

fn is_reserved_provider(provider: &str) -> bool {
    matches!(provider, "chatgpt" | "telegram" | "email" | "fcm")
}

fn is_plan_provider(provider: &str) -> bool {
    matches!(provider, "opencode-go" | "commandcode")
}

fn validate_segment(kind: &str, value: &str) -> Result<(), String> {
    if value.is_empty()
        || !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(format!("the {kind} segment is malformed"));
    }
    Ok(())
}

fn validate_env_name(name: &str) -> Result<(), String> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err("the environment reference has no variable name".to_string());
    };
    if !(first.is_ascii_alphabetic() || first == '_')
        || !chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        return Err("the environment variable name is malformed".to_string());
    }
    Ok(())
}
