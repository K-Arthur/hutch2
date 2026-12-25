//! xAI `grok-imagine-video-1.5` / `1.5-lite` adapter implementing the async
//! submit → poll → download → cancel lifecycle over `HttpTransport`.

use std::path::Path;

use crate::json::Json;
use crate::provider::HttpTransport;

use super::VideoGenAdapter;
use super::http_util::{
    delete_request, download_to_path, extract_host, is_loopback_host, json_request, map_http_error,
};
use super::types::{
    GenJobHandle, GenJobStatus, GeneratedAsset, VideoGenError, VideoGenErrorKind, VideoGenEstimate,
    VideoGenMode, VideoGenRequest, VideoGenResolution, VideoGenStage,
};

pub const DEFAULT_BASE_URL: &str = "https://api.x.ai/v1";
pub const MODEL_LITE: &str = "grok-imagine-video-1.5-lite";
pub const MODEL_FULL: &str = "grok-imagine-video-1.5";
const DEFAULT_HOSTS: [&str; 3] = ["api.x.ai", "vidgen.x.ai", "assets.x.ai"];

pub struct XaiVideoAdapter {
    base_url: String,
    allowed_hosts: Vec<String>,
    allow_loopback_http: bool,
}

impl XaiVideoAdapter {
    pub fn new() -> Self {
        Self::with_base_url(DEFAULT_BASE_URL)
    }

    pub fn with_base_url(base_url: &str) -> Self {
        let trimmed = base_url.trim_end_matches('/').to_string();
        let mut hosts: Vec<String> = DEFAULT_HOSTS.iter().map(|h| (*h).to_string()).collect();
        let mut allow_loopback = false;
        if let Some(host) = extract_host(&trimmed) {
            if !hosts.iter().any(|h| h.eq_ignore_ascii_case(&host)) {
                hosts.push(host.clone());
            }
            if trimmed.starts_with("http://") && is_loopback_host(&host) {
                allow_loopback = true;
            }
        }
        Self {
            base_url: trimmed,
            allowed_hosts: hosts,
            allow_loopback_http: allow_loopback,
        }
    }
}

impl Default for XaiVideoAdapter {
    fn default() -> Self {
        Self::new()
    }
}

fn rate_per_sec(model: &str, res: VideoGenResolution) -> Result<f64, VideoGenError> {
    let rates = match model {
        MODEL_LITE => (0.02, 0.05, 0.08),
        MODEL_FULL => (0.05, 0.10, 0.15),
        other => {
            return Err(VideoGenError::invalid(
                "videogen_unknown_model",
                format!("unknown xAI video model: {other}"),
            ));
        }
    };
    Ok(match res {
        VideoGenResolution::P480 => rates.0,
        VideoGenResolution::P720 => rates.1,
        VideoGenResolution::P1080 => rates.2,
    })
}

fn build_submit_body(req: &VideoGenRequest) -> Json {
    let mut fields = vec![
        ("model", Json::string(&req.model)),
        ("mode", Json::string(req.mode.as_str())),
        ("prompt", Json::string(&req.prompt)),
        ("duration", Json::from(req.duration_s)),
        ("aspect_ratio", Json::string(&req.aspect_ratio)),
        ("resolution", Json::string(req.resolution.as_str())),
    ];
    let c = &req.continuity;
    if let Some(seed) = c.seed {
        fields.push(("seed", Json::from(seed)));
    }
    if !c.reference_images.is_empty() {
        fields.push((
            "reference_images",
            Json::Array(c.reference_images.iter().map(|r| r.to_json()).collect()),
        ));
    }
    if let Some(path) = &c.first_frame_path {
        fields.push(("first_frame", Json::string(path)));
    }
    if !c.key_frames.is_empty() {
        fields.push((
            "key_frames",
            Json::Array(c.key_frames.iter().map(Json::string).collect()),
        ));
    }
    if let Some(path) = &c.last_frame_path {
        fields.push(("last_frame", Json::string(path)));
    }
    if let Some(path) = &c.source_clip_path {
        fields.push(("source_clip", Json::string(path)));
    }
    if let Some(id) = &c.extend_from_asset_id {
        fields.push(("extend_from_asset_id", Json::string(id)));
    }
    Json::object(fields)
}

fn parse_status(body: &Json) -> GenJobStatus {
    let state = body
        .get("status")
        .and_then(Json::as_str)
        .unwrap_or("pending")
        .to_ascii_lowercase();
    match state.as_str() {
        "succeeded" | "completed" | "done" => {
            let video = body.get("video").unwrap_or(body);
            let url = video
                .get("url")
                .or_else(|| body.get("download_url"))
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string();
            if url.is_empty() {
                return GenJobStatus::Failed {
                    code: "videogen_missing_url".to_string(),
                    message: "xAI job completed without a video URL".to_string(),
                    retryable: false,
                };
            }
            GenJobStatus::Succeeded {
                download_url: url,
                width: video.get("width").and_then(Json::as_u32),
                height: video.get("height").and_then(Json::as_u32),
                duration_s: video.get("duration").and_then(Json::as_f64),
                sha256: video
                    .get("sha256")
                    .and_then(Json::as_str)
                    .map(str::to_string),
                seed: body
                    .get("seed")
                    .or_else(|| video.get("seed"))
                    .and_then(Json::as_u64),
            }
        }
        "failed" | "error" => GenJobStatus::Failed {
            code: "videogen_remote_failed".to_string(),
            message: body
                .get("error")
                .and_then(|e| e.get("message").or(Some(e)))
                .and_then(Json::as_str)
                .unwrap_or("xAI generation failed")
                .to_string(),
            retryable: false,
        },
        "cancelled" | "canceled" => GenJobStatus::Cancelled,
        "running" | "in_progress" | "processing" => GenJobStatus::Running {
            progress_pct: body.get("progress").and_then(Json::as_f64),
        },
        _ => GenJobStatus::Pending,
    }
}

impl VideoGenAdapter for XaiVideoAdapter {
    fn id(&self) -> &'static str {
        "xai"
    }

    fn display_name(&self) -> &'static str {
        "xAI Grok Imagine Video"
    }

    fn supported_modes(&self) -> &'static [VideoGenMode] {
        &VideoGenMode::ALL
    }

    fn allowed_hosts(&self) -> &[String] {
        &self.allowed_hosts
    }

    fn default_model(&self, stage: VideoGenStage) -> &'static str {
        match stage {
            VideoGenStage::Draft => MODEL_LITE,
            VideoGenStage::Final => MODEL_FULL,
        }
    }

    fn estimate_cost(&self, req: &VideoGenRequest) -> Result<VideoGenEstimate, VideoGenError> {
        let rate = rate_per_sec(&req.model, req.resolution)?;
        let usd = (rate * req.duration_s as f64 * 10_000.0).round() / 10_000.0;
        Ok(VideoGenEstimate {
            provider: self.id().to_string(),
            model: req.model.clone(),
            resolution: req.resolution,
            duration_s: req.duration_s,
            usd,
            basis: "hutch_computed".to_string(),
        })
    }

    fn submit(
        &self,
        req: &VideoGenRequest,
        idempotency_key: &str,
        api_key: Option<&str>,
        transport: &dyn HttpTransport,
    ) -> Result<GenJobHandle, VideoGenError> {
        let url = format!("{}/videos/generations", self.base_url);
        let mut body = build_submit_body(req);
        if let Json::Object(ref mut entries) = body {
            entries.push(("idempotency_key".to_string(), Json::string(idempotency_key)));
        }
        let (status, headers, reply) = json_request(transport, "POST", &url, api_key, Some(&body))?;
        if !(200..300).contains(&status) {
            return Err(map_http_error(self.id(), status, &headers, &reply, api_key));
        }
        let remote_id = reply
            .get("request_id")
            .or_else(|| reply.get("id"))
            .and_then(Json::as_str)
            .ok_or_else(|| {
                VideoGenError::new(
                    VideoGenErrorKind::Permanent,
                    "videogen_missing_id",
                    "xAI submit reply missing request_id",
                )
            })?
            .to_string();
        Ok(GenJobHandle {
            adapter: self.id().to_string(),
            model: req.model.clone(),
            remote_job_id: remote_id.clone(),
            status_url: Some(format!("{}/videos/{remote_id}", self.base_url)),
            cancel_url: Some(format!("{}/videos/{remote_id}", self.base_url)),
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
            .unwrap_or_else(|| format!("{}/videos/{}", self.base_url, handle.remote_job_id));
        let (status, headers, reply) = json_request(transport, "GET", &url, api_key, None)?;
        if status == 429 || status >= 400 {
            return Err(map_http_error(self.id(), status, &headers, &reply, api_key));
        }
        Ok(parse_status(&reply))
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
            self.allow_loopback_http,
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
            .unwrap_or_else(|| format!("{}/videos/{}", self.base_url, handle.remote_job_id));
        let _ = delete_request(transport, &url, api_key)?;
        Ok(())
    }
}
