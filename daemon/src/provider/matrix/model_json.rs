//! JSON read-model methods for matrix metadata types.

use crate::json::Json;

use super::model::{AuthRoute, EndpointVariant, ProviderIntegration};

impl AuthRoute {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("kind", Json::string(self.kind.as_str())),
            ("label", Json::string(self.label)),
            ("status", Json::string(self.status.as_str())),
            ("billing", Json::string(self.billing.as_str())),
            ("note", Json::string(self.note)),
            ("alternative", Json::from(self.alternative)),
        ])
    }
}

impl EndpointVariant {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("id", Json::string(self.id)),
            ("label", Json::string(self.label)),
            ("api_base", Json::string(self.api_base)),
            ("region", Json::from(self.region)),
            ("note", Json::string(self.note)),
        ])
    }
}

impl ProviderIntegration {
    pub fn to_json(&self) -> Json {
        let mut entries = self.identity_json();
        entries.extend(self.route_json());
        Json::Object(entries)
    }

    fn identity_json(&self) -> Vec<(String, Json)> {
        vec![
            ("id".to_string(), Json::string(self.id)),
            ("name".to_string(), Json::string(self.display_name)),
            ("group".to_string(), Json::string(self.group.as_str())),
            ("category".to_string(), Json::string(self.group.category())),
            ("status".to_string(), Json::string(self.status.as_str())),
            ("kind".to_string(), Json::string(self.kind.as_str())),
            ("protocol".to_string(), Json::string(self.protocol.as_str())),
            ("compatible_of".to_string(), Json::from(self.compatible_of)),
            ("api_base".to_string(), Json::from(self.api_base)),
            ("models_url".to_string(), Json::from(self.models_url)),
            (
                "models_shape".to_string(),
                Json::string(self.models_shape.as_str()),
            ),
            ("billing".to_string(), Json::string(self.billing.as_str())),
            ("plan".to_string(), Json::from(self.plan)),
            ("local".to_string(), Json::from(self.local)),
        ]
    }

    fn route_json(&self) -> Vec<(String, Json)> {
        vec![
            (
                "aliases".to_string(),
                Json::Array(self.aliases.iter().map(|a| Json::string(*a)).collect()),
            ),
            (
                "auth_routes".to_string(),
                Json::Array(self.auth.iter().map(AuthRoute::to_json).collect()),
            ),
            (
                "runtimes".to_string(),
                Json::Array(
                    self.runtimes
                        .iter()
                        .map(|id| Json::string(id.as_str()))
                        .collect(),
                ),
            ),
            (
                "capabilities".to_string(),
                Json::Array(
                    self.capabilities
                        .iter()
                        .map(|name| Json::string(name.as_str()))
                        .collect(),
                ),
            ),
            (
                "not_wired".to_string(),
                Json::Array(
                    self.not_wired
                        .iter()
                        .map(|name| Json::string(name.as_str()))
                        .collect(),
                ),
            ),
            (
                "endpoints".to_string(),
                Json::Array(
                    self.endpoints
                        .iter()
                        .map(EndpointVariant::to_json)
                        .collect(),
                ),
            ),
            (
                "prohibited_reason".to_string(),
                Json::from(self.prohibition),
            ),
            ("notes".to_string(), Json::string(self.notes)),
        ]
    }
}
