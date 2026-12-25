use crate::json::Json;

use super::super::store_config::LoadedConfig;

pub(super) fn list(config: &LoadedConfig) -> Json {
    let mut data = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for provider_id in &config.router.provider_order {
        push_provider_models(&mut data, &mut seen, config, provider_id);
    }
    for provider_id in config.providers.keys() {
        push_provider_models(&mut data, &mut seen, config, provider_id);
    }
    Json::object(vec![
        ("object", Json::string("list")),
        ("data", Json::Array(data)),
    ])
}

fn push_provider_models(
    data: &mut Vec<Json>,
    seen: &mut std::collections::BTreeSet<String>,
    config: &LoadedConfig,
    provider_id: &str,
) {
    let Some(record) = config.providers.get(provider_id) else {
        return;
    };
    for model in &record.models {
        if seen.insert(model.id.clone()) {
            let capabilities =
                crate::provider::registry::model_capabilities(&record.provider, model);
            data.push(Json::object(vec![
                ("id", Json::string(&model.id)),
                ("object", Json::string("model")),
                ("owned_by", Json::string(provider_id)),
                ("capabilities", capabilities.to_json()),
            ]));
        }
    }
}
