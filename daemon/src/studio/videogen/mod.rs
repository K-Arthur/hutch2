//! Provider-agnostic generative video adapter trait (`VideoGenAdapter`) for
//! async B-roll, reference-continuity, pinned-frames, clip editing and clip
//! extension workflows strictly guarded by Hutch spend caps and 480p drafts.

pub mod guard;
mod http_util;
pub mod local;
pub mod meta_muse;
mod parse;
pub mod runner;
pub mod service;
pub mod store;
pub mod types;
pub mod xai;

use std::path::Path;

use crate::json::Json;
use crate::provider::HttpTransport;
use crate::provider::credentials::CredentialStore;

pub use local::LocalVideoAdapter;
pub use meta_muse::MetaMuseAdapter;
pub use runner::{ActiveJobGuard, PollClock, PollPolicy, SystemPollClock, run_poll_loop};
pub use service::VideoGenManager;
pub use types::{
    ContinuitySpec, GenJobHandle, GenJobStatus, GeneratedAsset, ReferenceImage,
    SyntheticProvenance, VideoGenError, VideoGenErrorKind, VideoGenEstimate, VideoGenMode,
    VideoGenRequest, VideoGenResolution, VideoGenStage,
};
pub use xai::XaiVideoAdapter;

pub trait VideoGenAdapter: Send + Sync {
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn supported_modes(&self) -> &'static [VideoGenMode];
    fn allowed_hosts(&self) -> &[String];
    fn default_model(&self, stage: VideoGenStage) -> &'static str;
    fn estimate_cost(&self, req: &VideoGenRequest) -> Result<VideoGenEstimate, VideoGenError>;
    fn submit(
        &self,
        req: &VideoGenRequest,
        idempotency_key: &str,
        api_key: Option<&str>,
        transport: &dyn HttpTransport,
    ) -> Result<GenJobHandle, VideoGenError>;
    fn poll(
        &self,
        handle: &GenJobHandle,
        api_key: Option<&str>,
        transport: &dyn HttpTransport,
    ) -> Result<GenJobStatus, VideoGenError>;
    fn download(
        &self,
        download_url: &str,
        dest: &Path,
        expected_sha256: Option<&str>,
        max_bytes: u64,
        api_key: Option<&str>,
        transport: &dyn HttpTransport,
    ) -> Result<GeneratedAsset, VideoGenError>;
    fn cancel(
        &self,
        handle: &GenJobHandle,
        api_key: Option<&str>,
        transport: &dyn HttpTransport,
    ) -> Result<(), VideoGenError>;
}

pub fn select_adapter(
    id: &str,
    app_data: &Path,
) -> Result<Box<dyn VideoGenAdapter>, VideoGenError> {
    let base_url = store::provider_config(app_data, id)
        .and_then(|c| c.get("base_url").and_then(Json::as_str).map(str::to_string));
    match id {
        "xai" => Ok(Box::new(match base_url {
            Some(url) => XaiVideoAdapter::with_base_url(&url),
            None => XaiVideoAdapter::new(),
        })),
        "meta_muse" => Ok(Box::new(match base_url {
            Some(url) => MetaMuseAdapter::with_base_url(&url),
            None => MetaMuseAdapter::new(),
        })),
        "local" => Ok(Box::new(match base_url {
            Some(url) => LocalVideoAdapter::with_base_url(&url)?,
            None => LocalVideoAdapter::new(),
        })),
        other => Err(VideoGenError::invalid(
            "videogen_unknown_adapter",
            format!("unknown videogen adapter: {other}"),
        )),
    }
}

pub fn list_adapters_json(app_data: &Path, credentials: &dyn CredentialStore) -> Json {
    let modes = Json::Array(
        VideoGenMode::ALL
            .iter()
            .map(|m| Json::string(m.as_str()))
            .collect(),
    );
    let ids = ["xai", "meta_muse", "local"];
    let mut entries = Vec::new();
    for id in ids {
        let Ok(adapter) = select_adapter(id, app_data) else {
            continue;
        };
        let cfg = store::provider_config(app_data, id);
        let cred_ref = cfg
            .as_ref()
            .and_then(|c| {
                c.get("credential_ref")
                    .and_then(Json::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| format!("keychain:hutch/videogen/{id}"));
        let key_present = credentials.videogen_key_present(&cred_ref).unwrap_or(false);
        entries.push(Json::object(vec![
            ("id", Json::string(adapter.id())),
            ("display_name", Json::string(adapter.display_name())),
            (
                "draft_model",
                Json::string(adapter.default_model(VideoGenStage::Draft)),
            ),
            (
                "final_model",
                Json::string(adapter.default_model(VideoGenStage::Final)),
            ),
            ("modes", modes.clone()),
            ("configured", Json::from(key_present || id == "local")),
            ("key_present", Json::from(key_present)),
            ("requires_key", Json::from(id != "local")),
        ]));
    }
    Json::Array(entries)
}
