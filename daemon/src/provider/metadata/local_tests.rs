use crate::provider::http::{HttpRequest, HttpResponse, HttpTransport};
use crate::provider::types::{AuthMethod, ProviderAuth, ProviderInfo, ProviderKind};

use super::*;
use crate::provider::metadata::list_local_models;

struct LocalHttp;

impl HttpTransport for LocalHttp {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        if request.url.ends_with("/api/v1/models") {
            return Ok(HttpResponse {
                status: 200,
                body: r#"{"data":[{"id":"local-v1","max_context_length":32768,"capabilities":["tools","vision"]}]}"#.to_string(),
            });
        }
        if request.url.ends_with("/v1/models") {
            return Ok(HttpResponse {
                status: 200,
                body: r#"{"data":[{"id":"served-model","max_model_len":65536}]}"#.to_string(),
            });
        }
        Ok(HttpResponse {
            status: 404,
            body: "{}".to_string(),
        })
    }
}

fn provider(id: &str, kind: ProviderKind, base: &str) -> ProviderInfo {
    ProviderInfo {
        id: id.to_string(),
        kind,
        display_name: id.to_string(),
        api_base: base.to_string(),
        auth: ProviderAuth {
            method: AuthMethod::None,
            credential_ref: "env:HUTCH_LOCAL_AUTH_NONE".to_string(),
        },
        ..Default::default()
    }
}

#[test]
fn lmstudio_v1_native_probe_and_vllm_max_model_len_are_validated_live() {
    let lmstudio = provider(
        "lmstudio",
        ProviderKind::LmStudio,
        "http://127.0.0.1:1234/v1",
    );
    let listed = list_local_models(&lmstudio, &LocalHttp).expect("lmstudio models");
    assert_eq!(listed[0].id, "local-v1");
    assert_eq!(listed[0].context_length, Some(32_768));
    let metadata = other(
        &lmstudio,
        &[ModelSpec {
            id: "local-v1".to_string(),
            tier: Tier::Local,
        }],
        None,
        &LocalHttp,
    )
    .expect("lmstudio metadata");
    assert_eq!(metadata[0].supported_parameters, vec!["tools", "vision"]);
    assert!(metadata[0].modalities.contains(&"image".to_string()));

    let vllm = provider("vllm", ProviderKind::Local, "http://127.0.0.1:8000/v1");
    let listed = list_local_models(&vllm, &LocalHttp).expect("vllm models");
    assert_eq!(listed[0].id, "served-model");
    assert_eq!(listed[0].context_length, Some(65_536));
    let metadata = other(
        &vllm,
        &[ModelSpec {
            id: "served-model".to_string(),
            tier: Tier::Local,
        }],
        None,
        &LocalHttp,
    )
    .expect("vllm metadata");
    assert_eq!(metadata[0].context_length, 65_536);
    assert!(metadata[0].supported_parameters.is_empty());
}
