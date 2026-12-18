use std::path::Path;

use crate::json::Json;
use crate::provider::routing::PinnedRoute;
use crate::provider::store_config::{LoadedConfig, load_config};
use crate::provider::types::{Difficulty, ProviderKind, ProviderRecord};

use super::PrivateStart;

#[derive(Clone, Debug)]
pub struct ChoiceError {
    pub code: &'static str,
    pub message: String,
}

impl ChoiceError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct PrivateChoice {
    pub provider_id: String,
    pub provider_name: String,
    pub provider_kind: ProviderKind,
    pub model: String,
    pub local: bool,
}

impl PrivateChoice {
    pub fn start(&self) -> PrivateStart {
        PrivateStart {
            pinned: PinnedRoute {
                provider_id: self.provider_id.clone(),
                model_id: self.model.clone(),
            },
            provider_name: self.provider_name.clone(),
            local: self.local,
        }
    }
}

pub fn resolve_choice(
    app_data: &Path,
    bot_id: &str,
    model: Option<&str>,
    provider: Option<&str>,
) -> Result<PrivateChoice, ChoiceError> {
    let config = load_config(app_data)
        .map_err(|message| ChoiceError::new("private_config_unavailable", message))?;
    resolve_choice_from(&config, bot_id, model, provider)
}

pub fn resolve_choice_from(
    config: &LoadedConfig,
    bot_id: &str,
    model: Option<&str>,
    provider: Option<&str>,
) -> Result<PrivateChoice, ChoiceError> {
    let (record, model_id) = configured(config, bot_id, model, provider)?;
    let info = &record.provider;
    Ok(PrivateChoice {
        provider_id: info.id.clone(),
        provider_name: info.display_name.clone(),
        provider_kind: info.kind,
        model: model_id,
        local: info.kind.is_local(),
    })
}

fn configured<'a>(
    config: &'a LoadedConfig,
    bot_id: &str,
    model: Option<&str>,
    provider: Option<&str>,
) -> Result<(&'a ProviderRecord, String), ChoiceError> {
    let (provider_id, model_id) = requested(config, bot_id, model, provider);
    match provider_id {
        Some(provider_id) => provider_model(config, &provider_id, model_id),
        None => unique_model(config, model_id),
    }
}

fn requested(
    config: &LoadedConfig,
    bot_id: &str,
    model: Option<&str>,
    provider: Option<&str>,
) -> (Option<String>, Option<String>) {
    let choice = config.router.bots.get(bot_id).cloned().unwrap_or_default();
    let rule = config
        .router
        .difficulty_rules
        .iter()
        .find(|rule| rule.difficulty == Difficulty::Standard);
    let explicit_provider = provider.map(str::to_string);
    let explicit_model = model.map(str::to_string);
    let provider_id = match (&explicit_provider, &explicit_model) {
        (Some(_), _) => explicit_provider.clone(),
        (None, Some(_)) => None,
        (None, None) => choice
            .provider
            .or_else(|| rule.and_then(|rule| rule.provider.clone())),
    };
    let model_id = explicit_model
        .or(choice.model)
        .or_else(|| rule.and_then(|rule| rule.model.clone()));
    (provider_id, model_id)
}

fn provider_model<'a>(
    config: &'a LoadedConfig,
    provider_id: &str,
    model_id: Option<String>,
) -> Result<(&'a ProviderRecord, String), ChoiceError> {
    let record = config.providers.get(provider_id).ok_or_else(|| {
        ChoiceError::new(
            "unknown_private_provider",
            format!("no provider configuration for {provider_id}"),
        )
    })?;
    let model_id = model_id.ok_or_else(|| {
        ChoiceError::new(
            "private_model_required",
            "choose a model for the private run",
        )
    })?;
    if record.model(&model_id).is_none() {
        return Err(ChoiceError::new(
            "unknown_private_model",
            format!("provider {provider_id} does not list model {model_id}"),
        ));
    }
    Ok((record, model_id))
}

fn unique_model(
    config: &LoadedConfig,
    model_id: Option<String>,
) -> Result<(&ProviderRecord, String), ChoiceError> {
    let model_id = model_id.ok_or_else(|| {
        ChoiceError::new(
            "private_model_required",
            "choose a model for the private run",
        )
    })?;
    let matches: Vec<&ProviderRecord> = config
        .providers
        .values()
        .filter(|provider| provider.model(&model_id).is_some())
        .collect();
    match matches.as_slice() {
        [] => Err(ChoiceError::new(
            "unknown_private_model",
            format!("no configured provider lists model {model_id}"),
        )),
        [record] => Ok((*record, model_id)),
        _ => Err(ChoiceError::new(
            "ambiguous_private_model",
            format!("model {model_id} is listed by more than one provider; name the provider"),
        )),
    }
}

pub fn preview_json(choice: &PrivateChoice) -> Json {
    let warning = (!choice.local).then(|| {
        format!(
            "This private chat sends your messages to {}. Hutch saves nothing, reads no memory and syncs nothing, but {} sees the conversation.",
            choice.provider_name, choice.provider_name
        )
    });
    Json::object(vec![
        ("model", Json::string(&choice.model)),
        ("provider", Json::string(&choice.provider_id)),
        ("provider_name", Json::string(&choice.provider_name)),
        ("provider_kind", Json::string(choice.provider_kind.as_str())),
        ("local", Json::from(choice.local)),
        ("fully_private", Json::from(choice.local)),
        ("warning", Json::from(warning)),
        (
            "local_option",
            Json::string("A model on this computer is the only fully private option."),
        ),
    ])
}
