//! Local open-source fallback adapter (e.g., LTX-Video / Wan2.1 served on
//! loopback HTTP). Zero cloud spend and strictly loopback-confined.

use std::path::Path;

use crate::json::Json;
use crate::provider::HttpTransport;

use super::VideoGenAdapter;
use super::http_util::{
    delete_request, download_to_path, extract_host, is_loopback_host, json_request, map_http_error,
};
use super::types::{
    GenJobHandle, GenJobStatus, GeneratedAsset, VideoGenError, VideoGenErrorKind, VideoGenEstimate,
    VideoGenMode, VideoGenRequest, VideoGenStage,
};

pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:8188";
pub const MODEL_DRAFT: &str = "ltx-video-local";
pub const MODEL_FINAL: &str = "wan2.1-local";

pub struct LocalVideoAdapter {
    base_url: String,
    allowed_hosts: Vec<String>,
}

impl LocalVideoAdapter {
    pub fn new() -> Self {
        Self::with_base_url(DEFAULT_BASE_URL).expect("default loopback URL")
    }

    pub fn with_base_url(base_url: &str) -> Result<Self, VideoGenError> {
        let trimmed = base_url.trim_end_matches('/').to_string();
        let host = extract_host(&trimmed).ok_or_else(|| {
            VideoGenError::new(
                VideoGenErrorKind::SsrfBlocked,
                "videogen_invalid_url",
                "local adapter URL has no valid host",
            )
        })?;
        if !is_loopback_host(&host) {
            return Err(VideoGenError::new(
                VideoGenErrorKind::SsrfBlocked,
                "videogen_loopback_required",
                format!("local adapter refuses non-loopback host {host}"),
            ));
        }
        Ok(Self {
            base_url: trimmed,
            allowed_hosts: vec![host],
        })
    }
}

impl Default for LocalVideoAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl VideoGenAdapter for LocalVideoAdapter {
    fn id(&self) -> &'static str {
        "local"
    }

    fn display_name(&self) -> &'static str {
        "Local Open-Source Video (LTX / Wan2.1)"
    }

    fn supported_modes(&self) -> &'static [VideoGenMode] {
        &VideoGenMode::ALL
    }

    fn allowed_hosts(&self) -> &[String] {
        &self.allowed_hosts
    }

    fn default_model(&self, stage: VideoGenStage) -> &'static str {
        match stage {
            VideoGenStage::Draft => MODEL_DRAFT,
            VideoGenStage::Final => MODEL_FINAL,
        }
    }

    fn estimate_cost(&self, req: &VideoGenRequest) -> Result<VideoGenEstimate, VideoGenError> {
        if !matches!(req.model.as_str(), MODEL_DRAFT | MODEL_FINAL) {
            return Err(VideoGenError::invalid(
                "videogen_unknown_model",
                format!("unknown local video model: {}", req.model),
            ));
        }
        Ok(VideoGenEstimate {
            provider: self.id().to_string(),
            model: req.model.clone(),
            resolution: req.resolution,
            duration_s: req.duration_s,
            usd: 0.0,
            basis: "local_zero_cost".to_string(),
        })
    }

    fn submit(
        &self,
        req: &VideoGenRequest,
        idempotency_key: &str,
        api_key: Option<&str>,
        transport: &dyn HttpTransport,
    ) -> Result<GenJobHandle, VideoGenError> {
        let url = format!("{}/jobs", self.base_url);
        let mut body = req.to_json();
        if let Json::Object(ref mut entries) = body {
            entries.push(("idempotency_key".to_string(), Json::string(idempotency_key)));
        }
        let (status, headers, reply) = json_request(transport, "POST", &url, api_key, Some(&body))?;
        if !(200..300).contains(&status) {
            return Err(map_http_error(self.id(), status, &headers, &reply, api_key));
        }
        let remote_id = reply
            .get("job_id")
            .or_else(|| reply.get("id"))
            .and_then(Json::as_str)
            .ok_or_else(|| {
                VideoGenError::new(
                    VideoGenErrorKind::Permanent,
                    "videogen_missing_id",
                    "local adapter submit reply missing job_id",
                )
            })?
            .to_string();
        Ok(GenJobHandle {
            adapter: self.id().to_string(),
            model: req.model.clone(),
            remote_job_id: remote_id.clone(),
            status_url: Some(format!("{}/jobs/{remote_id}", self.base_url)),
            cancel_url: Some(format!("{}/jobs/{remote_id}", self.base_url)),
            seed: reply
                .get("seed")
                .and_then(Json::as_u64)
                .or(req.continuity.seed),
        })
    }

    fn poll(
        &self,
        handle: &GenJobHandle,
        api_key: Option<&str>,
        transport: &dyn HttpTransport,
    ) -> Result<GenJobStatus, VideoGenError> {
        let url = handle
            .status_url
            .clone()
            .unwrap_or_else(|| format!("{}/jobs/{}", self.base_url, handle.remote_job_id));
        let (status, headers, reply) = json_request(transport, "GET", &url, api_key, None)?;
        if status == 429 || status >= 400 {
            return Err(map_http_error(self.id(), status, &headers, &reply, api_key));
        }
        let state = reply
            .get("status")
            .and_then(Json::as_str)
            .unwrap_or("pending")
            .to_ascii_lowercase();
        Ok(match state.as_str() {
            "succeeded" | "completed" => {
                let url = reply
                    .get("download_url")
                    .or_else(|| reply.get("url"))
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_string();
                GenJobStatus::Succeeded {
                    download_url: url,
                    width: reply.get("width").and_then(Json::as_u32),
                    height: reply.get("height").and_then(Json::as_u32),
                    duration_s: reply.get("duration").and_then(Json::as_f64),
                    sha256: reply
                        .get("sha256")
                        .and_then(Json::as_str)
                        .map(str::to_string),
                    seed: reply.get("seed").and_then(Json::as_u64),
                }
            }
            "failed" => GenJobStatus::Failed {
                code: "videogen_local_failed".to_string(),
                message: reply
                    .get("error")
                    .and_then(Json::as_str)
                    .unwrap_or("local video job failed")
                    .to_string(),
                retryable: false,
            },
            "cancelled" => GenJobStatus::Cancelled,
            "running" => GenJobStatus::Running {
                progress_pct: reply.get("progress").and_then(Json::as_f64),
            },
            _ => GenJobStatus::Pending,
        })
    }

    fn download(
        &self,
        download_url: &str,
        dest: &Path,
        expected_sha256: Option<&str>,
        max_bytes: u64,
        api_key: Option<&str>,
        transport: &dyn HttpTransport,
    ) -> Result<GeneratedAsset, VideoGenError> {
        download_to_path(
            download_url,
            dest,
            api_key,
            &self.allowed_hosts,
            true,
            max_bytes,
            expected_sha256,
            transport,
        )
    }

    fn cancel(
        &self,
        handle: &GenJobHandle,
        api_key: Option<&str>,
        transport: &dyn HttpTransport,
    ) -> Result<(), VideoGenError> {
        let url = handle
            .cancel_url
            .clone()
            .unwrap_or_else(|| format!("{}/jobs/{}", self.base_url, handle.remote_job_id));
        let _ = delete_request(transport, &url, api_key)?;
        Ok(())
    }
}
