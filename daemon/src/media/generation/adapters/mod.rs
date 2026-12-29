//! Provider media adapters behind one submit / poll / download / cancel
//! contract. Each adapter speaks the provider's documented HTTP API through
//! `HttpTransport`; no adapter reads credentials or files on its own.

mod comfyui;
mod comfyui_workflow;
#[cfg(test)]
pub(crate) use comfyui_workflow::validate_workflow;
mod deepgram;
mod elevenlabs;
mod fal;
mod fal_output;
mod google;
mod google_image;
mod google_media;
pub(crate) mod http;
mod minimax;
mod minimax_audio;
mod openai;
mod openai_media;
mod pixverse;
mod runway;
mod xai;

use crate::json::Json;
use crate::media::providers::MediaProvider;
use crate::provider::http::HttpTransport;

use super::error::GenError;
use super::types::GenerationRequest;

pub struct AdapterContext<'a> {
    pub provider: &'static MediaProvider,
    pub base_url: String,
    pub api_key: String,
    pub transport: &'a dyn HttpTransport,
    pub max_download_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct RemoteHandle {
    pub remote_id: String,
    pub status_url: Option<String>,
    pub cancel_url: Option<String>,
    pub state: Json,
}

impl RemoteHandle {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("remote_id", Json::string(&self.remote_id)),
            ("status_url", Json::from(self.status_url.clone())),
            ("cancel_url", Json::from(self.cancel_url.clone())),
            ("state", self.state.clone()),
        ])
    }

    pub fn from_json(value: &Json) -> Option<Self> {
        let remote_id = value.get("remote_id").and_then(Json::as_str)?.to_string();
        Some(Self {
            remote_id,
            status_url: value
                .get("status_url")
                .and_then(Json::as_str)
                .map(str::to_string),
            cancel_url: value
                .get("cancel_url")
                .and_then(Json::as_str)
                .map(str::to_string),
            state: value.get("state").cloned().unwrap_or(Json::Null),
        })
    }
}

#[derive(Clone, Debug)]
pub struct ProviderOutput {
    pub text: Option<String>,
    pub download_url: Option<String>,
    pub inline_base64: Option<String>,
    pub inline_bytes: Option<Vec<u8>>,
    pub mime_hint: Option<String>,
    pub duration_s: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub provider_job_id: Option<String>,
    pub seed: Option<u64>,
    pub usage: Json,
}

impl Default for ProviderOutput {
    fn default() -> Self {
        Self {
            text: None,
            download_url: None,
            inline_base64: None,
            inline_bytes: None,
            mime_hint: None,
            duration_s: None,
            width: None,
            height: None,
            provider_job_id: None,
            seed: None,
            usage: Json::Null,
        }
    }
}

impl ProviderOutput {
    pub fn from_text(text: String) -> Self {
        Self {
            text: Some(text),
            usage: Json::Object(Vec::new()),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug)]
pub enum SubmitOutcome {
    Pending(RemoteHandle),
    Completed(ProviderOutput),
}

#[derive(Clone, Debug)]
pub enum PollOutcome {
    Pending {
        progress: Option<f64>,
    },
    Running {
        progress: Option<f64>,
    },
    Completed(ProviderOutput),
    Failed {
        code: String,
        message: String,
        retryable: bool,
    },
    Cancelled,
}

pub trait MediaAdapter: Send + Sync {
    fn id(&self) -> &'static str;

    /// Read-only or local probe proving the connection works. Provider-specific
    /// credential failures map to 401 and never leak the key.
    fn check(&self, ctx: &AdapterContext<'_>) -> Result<Json, GenError>;

    fn submit(
        &self,
        request: &GenerationRequest,
        ctx: &AdapterContext<'_>,
    ) -> Result<SubmitOutcome, GenError>;

    fn poll(
        &self,
        handle: &RemoteHandle,
        request: &GenerationRequest,
        ctx: &AdapterContext<'_>,
    ) -> Result<PollOutcome, GenError>;

    fn cancel(&self, handle: &RemoteHandle, ctx: &AdapterContext<'_>) -> Result<(), GenError>;

    fn download(
        &self,
        output: &ProviderOutput,
        ctx: &AdapterContext<'_>,
    ) -> Result<Vec<u8>, GenError>;
}

pub fn adapter_for(id: &str) -> Option<Box<dyn MediaAdapter>> {
    match id {
        "openai-media" => Some(Box::new(openai::OpenAiAdapter)),
        "google-media" => Some(Box::new(google::GoogleAdapter)),
        "xai-media" => Some(Box::new(xai::XaiAdapter)),
        "minimax-media" => Some(Box::new(minimax::MiniMaxAdapter)),
        "fal" => Some(Box::new(fal::FalAdapter)),
        "comfyui" => Some(Box::new(comfyui::ComfyUiAdapter)),
        "runway" => Some(Box::new(runway::RunwayAdapter)),
        "pixverse" => Some(Box::new(pixverse::PixverseAdapter)),
        "deepgram" => Some(Box::new(deepgram::DeepgramAdapter)),
        "elevenlabs" => Some(Box::new(elevenlabs::ElevenLabsAdapter)),
        _ => None,
    }
}

pub fn base_url_for(
    provider: &MediaProvider,
    configured: Option<&str>,
) -> Result<String, GenError> {
    let raw = configured
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(provider.api_base);
    let policy = match provider.endpoint_policy {
        crate::media::providers::EndpointPolicyKind::Fixed => {
            crate::provider::network::EndpointPolicy::PublicHttps
        }
        crate::media::providers::EndpointPolicyKind::Custom => {
            crate::provider::network::EndpointPolicy::Custom
        }
    };
    crate::provider::network::validate_url(raw, policy).map_err(|error| {
        GenError::invalid(
            "invalid_media_endpoint",
            format!("{} endpoint is not allowed: {error}", provider.id),
        )
    })?;
    Ok(raw.trim_end_matches('/').to_string())
}
