//! Slot-family reference validation for `credentials/allowlist.rs`.

use super::SlotFamily;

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
    Vault {
        reference: String,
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
            Self::Vault { reference } => reference.clone(),
        }
    }
}

pub(super) fn validate_reference(
    family: SlotFamily,
    reference: &str,
) -> Result<SecretSlot, String> {
    if reference.starts_with("vault:") {
        let parsed = crate::vault::SecretRef::parse(reference)
            .map_err(|error| format!("the vault reference is invalid: {error}"))?;
        if !parsed.is_vault() {
            return Err("the vault reference is malformed".to_string());
        }
        return Ok(SecretSlot::Vault {
            reference: parsed.canonical(),
        });
    }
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
        "the reference must be vault:..., env:<NAME> or keychain:<service>/<provider>[/<slot>]"
            .to_string()
    })?;
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() == 4 && family == SlotFamily::MailCredential {
        return mail_keychain_slot(&parts, family);
    }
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

fn mail_keychain_slot(parts: &[&str], family: SlotFamily) -> Result<SecretSlot, String> {
    if !is_hutch_service(parts[0]) {
        return Err(format!(
            "keychain service {} is not Hutch's configured service",
            parts[0]
        ));
    }
    let bot = format!("{}/{}", parts[2], parts[3]);
    validate_family_slot(family, parts[1], Some(&bot))?;
    Ok(SecretSlot::Keychain {
        service: parts[0].to_string(),
        provider: parts[1].to_string(),
        bot: Some(bot),
    })
}

fn family_allows_env(family: SlotFamily) -> bool {
    matches!(
        family,
        SlotFamily::ProviderKey
            | SlotFamily::FcmCredential
            | SlotFamily::ChannelCredential
            | SlotFamily::VideoGenKey
            | SlotFamily::McpCredential
    )
}

fn validate_family_slot(
    family: SlotFamily,
    provider: &str,
    slot: Option<&str>,
) -> Result<(), String> {
    validate_segment("provider", provider)?;
    if let Some(slot) = slot
        && family != SlotFamily::MailCredential
    {
        validate_segment("slot", slot)?;
    }
    match family {
        SlotFamily::ProviderKey | SlotFamily::PlanKey | SlotFamily::ChatGptTokens => {
            validate_core_family(family, provider, slot)
        }
        SlotFamily::FcmCredential
        | SlotFamily::ChannelCredential
        | SlotFamily::PlatformTokens
        | SlotFamily::VideoGenKey
        | SlotFamily::McpCredential => validate_ext_family(family, provider, slot),
        SlotFamily::PublisherKey if provider != "publisher" || slot.is_some() => Err(
            "only the bot package publisher key slot (keychain:hutch/publisher) is allowed"
                .to_string(),
        ),
        SlotFamily::PublisherKey => Ok(()),
        SlotFamily::MailCredential => validate_mail_slot(provider, slot),
    }
}

fn validate_core_family(
    family: SlotFamily,
    provider: &str,
    _slot: Option<&str>,
) -> Result<(), String> {
    match family {
        SlotFamily::ProviderKey if is_reserved_provider(provider) => Err(format!(
            "provider slot {provider} belongs to another secret family"
        )),
        SlotFamily::PlanKey if !is_plan_provider(provider) => Err(
            "only registered plan-key provider slots are allowed (opencode-go, commandcode, qwen, zai, stepfun, volcengine, tencent, byteplus)"
                .to_string(),
        ),
        SlotFamily::ChatGptTokens if provider != "chatgpt" => {
            Err("only the ChatGPT token slots are allowed".to_string())
        }
        _ => Ok(()),
    }
}

fn validate_ext_family(
    family: SlotFamily,
    provider: &str,
    slot: Option<&str>,
) -> Result<(), String> {
    match family {
        SlotFamily::FcmCredential if provider != "fcm" || slot.is_some() => {
            Err("only the FCM credential slot is allowed".to_string())
        }
        SlotFamily::ChannelCredential if !matches!(provider, "telegram" | "email") => {
            Err("only telegram and email channel credential slots are allowed".to_string())
        }
        SlotFamily::PlatformTokens => validate_platform_slot(provider, slot),
        SlotFamily::VideoGenKey if provider != "videogen" => {
            Err("only videogen adapter key slots are allowed".to_string())
        }
        SlotFamily::VideoGenKey if !matches!(slot, Some("xai" | "meta_muse" | "local")) => {
            Err("videogen key slot must be xai, meta_muse or local".to_string())
        }
        SlotFamily::McpCredential => validate_mcp_slot(provider, slot),
        _ => Ok(()),
    }
}

fn validate_mcp_slot(provider: &str, slot: Option<&str>) -> Result<(), String> {
    if provider != "mcp" {
        return Err(
            "only MCP credential slots (keychain:hutch/mcp/<slot>) are allowed".to_string(),
        );
    }
    if slot.is_none() {
        return Err("an MCP credential reference needs a named slot".to_string());
    }
    Ok(())
}

fn validate_mail_slot(provider: &str, slot: Option<&str>) -> Result<(), String> {
    if provider != "mail" {
        return Err(
            "only mail credential slots (keychain:hutch/mail/<account>/<kind>) are allowed"
                .to_string(),
        );
    }
    let Some(slot) = slot else {
        return Err("a mail credential reference needs an account and kind".to_string());
    };
    let Some((account, kind)) = slot.split_once('/') else {
        return Err("a mail credential reference needs <account>/<kind>".to_string());
    };
    validate_segment("mail account", account)?;
    if !matches!(kind, "oauth" | "password" | "smtp" | "app") {
        return Err("mail credential kind must be oauth, password, smtp or app".to_string());
    }
    Ok(())
}

fn validate_platform_slot(provider: &str, slot: Option<&str>) -> Result<(), String> {
    if !matches!(
        provider,
        "youtube" | "instagram" | "tiktok" | "x" | "linkedin" | "bluesky"
    ) {
        return Err("only approved social platform token slots are allowed".to_string());
    }
    if slot.is_none() {
        return Err("a platform token reference needs an account slot".to_string());
    }
    Ok(())
}

fn is_hutch_service(service: &str) -> bool {
    service == "hutch" || service == crate::setup::catalog::keychain_service()
}

fn is_reserved_provider(provider: &str) -> bool {
    matches!(
        provider,
        "chatgpt" | "telegram" | "email" | "fcm" | "videogen" | "publisher" | "mail"
    )
}

fn is_plan_provider(provider: &str) -> bool {
    matches!(
        provider,
        "opencode-go"
            | "commandcode"
            | "qwen"
            | "zai"
            | "stepfun"
            | "volcengine"
            | "tencent"
            | "byteplus"
    )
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
