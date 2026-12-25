//! Shared types, enums, errors and JSON encodings for generative video.

use crate::json::Json;
use crate::sha256::sha256_hex;
use crate::studio::util::RouteError;

pub const DEFAULT_DRAFT_DURATION_S: u64 = 5;
pub const MAX_DRAFT_DURATION_S: u64 = 5;
pub const MAX_FINAL_DURATION_S: u64 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoGenMode {
    TextToVideo,
    ImageToVideo,
    ReferenceToVideo,
    PinnedFrames,
    EditClip,
    ExtendClip,
}

impl VideoGenMode {
    pub const ALL: [Self; 6] = [
        Self::TextToVideo,
        Self::ImageToVideo,
        Self::ReferenceToVideo,
        Self::PinnedFrames,
        Self::EditClip,
        Self::ExtendClip,
    ];

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "text_to_video" => Some(Self::TextToVideo),
            "image_to_video" => Some(Self::ImageToVideo),
            "reference_to_video" => Some(Self::ReferenceToVideo),
            "pinned_frames" => Some(Self::PinnedFrames),
            "edit_clip" => Some(Self::EditClip),
            "extend_clip" => Some(Self::ExtendClip),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TextToVideo => "text_to_video",
            Self::ImageToVideo => "image_to_video",
            Self::ReferenceToVideo => "reference_to_video",
            Self::PinnedFrames => "pinned_frames",
            Self::EditClip => "edit_clip",
            Self::ExtendClip => "extend_clip",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoGenResolution {
    P480,
    P720,
    P1080,
}

impl VideoGenResolution {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "480p" | "p480" => Some(Self::P480),
            "720p" | "p720" => Some(Self::P720),
            "1080p" | "p1080" => Some(Self::P1080),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::P480 => "480p",
            Self::P720 => "720p",
            Self::P1080 => "1080p",
        }
    }

    pub fn is_high_res(self) -> bool {
        matches!(self, Self::P720 | Self::P1080)
    }

    pub fn dims_for_aspect(self, aspect: &str) -> (u32, u32) {
        let short = match self {
            Self::P480 => 480,
            Self::P720 => 720,
            Self::P1080 => 1080,
        };
        let long = match self {
            Self::P480 => 854,
            Self::P720 => 1280,
            Self::P1080 => 1920,
        };
        match aspect {
            "9:16" => (short, long),
            "1:1" => (short, short),
            _ => (long, short),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoGenStage {
    Draft,
    Final,
}

impl VideoGenStage {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "draft" => Some(Self::Draft),
            "final" => Some(Self::Final),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Final => "final",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReferenceImage {
    pub path: String,
    pub role: String,
}

impl ReferenceImage {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("path", Json::string(&self.path)),
            ("role", Json::string(&self.role)),
        ])
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContinuitySpec {
    pub reference_images: Vec<ReferenceImage>,
    pub first_frame_path: Option<String>,
    pub key_frames: Vec<String>,
    pub last_frame_path: Option<String>,
    pub source_clip_path: Option<String>,
    pub extend_from_asset_id: Option<String>,
    pub seed: Option<u64>,
}

impl ContinuitySpec {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            (
                "reference_images",
                Json::Array(
                    self.reference_images
                        .iter()
                        .map(ReferenceImage::to_json)
                        .collect(),
                ),
            ),
            (
                "first_frame_path",
                Json::from(self.first_frame_path.clone()),
            ),
            (
                "key_frames",
                Json::Array(self.key_frames.iter().map(Json::string).collect()),
            ),
            ("last_frame_path", Json::from(self.last_frame_path.clone())),
            (
                "source_clip_path",
                Json::from(self.source_clip_path.clone()),
            ),
            (
                "extend_from_asset_id",
                Json::from(self.extend_from_asset_id.clone()),
            ),
            ("seed", Json::from(self.seed)),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct VideoGenRequest {
    pub adapter: String,
    pub model: String,
    pub mode: VideoGenMode,
    pub prompt: String,
    pub duration_s: u64,
    pub aspect_ratio: String,
    pub resolution: VideoGenResolution,
    pub stage: VideoGenStage,
    pub continuity: ContinuitySpec,
    pub contains_ai_face: bool,
}

impl VideoGenRequest {
    pub fn prompt_hash(&self) -> String {
        format!("sha256:{}", sha256_hex(self.prompt.as_bytes()))
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("adapter", Json::string(&self.adapter)),
            ("model", Json::string(&self.model)),
            ("mode", Json::string(self.mode.as_str())),
            ("prompt", Json::string(&self.prompt)),
            ("prompt_hash", Json::string(self.prompt_hash())),
            ("duration_s", Json::from(self.duration_s)),
            ("aspect_ratio", Json::string(&self.aspect_ratio)),
            ("resolution", Json::string(self.resolution.as_str())),
            ("stage", Json::string(self.stage.as_str())),
            ("continuity", self.continuity.to_json()),
            ("contains_ai_face", Json::from(self.contains_ai_face)),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct VideoGenEstimate {
    pub provider: String,
    pub model: String,
    pub resolution: VideoGenResolution,
    pub duration_s: u64,
    pub usd: f64,
    pub basis: String,
}

impl VideoGenEstimate {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("provider", Json::string(&self.provider)),
            ("model", Json::string(&self.model)),
            ("resolution", Json::string(self.resolution.as_str())),
            ("duration_s", Json::from(self.duration_s)),
            ("usd", Json::from(self.usd)),
            ("basis", Json::string(&self.basis)),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct GenJobHandle {
    pub adapter: String,
    pub model: String,
    pub remote_job_id: String,
    pub status_url: Option<String>,
    pub cancel_url: Option<String>,
    pub seed: Option<u64>,
}

impl GenJobHandle {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("adapter", Json::string(&self.adapter)),
            ("model", Json::string(&self.model)),
            ("remote_job_id", Json::string(&self.remote_job_id)),
            ("status_url", Json::from(self.status_url.clone())),
            ("cancel_url", Json::from(self.cancel_url.clone())),
            ("seed", Json::from(self.seed)),
        ])
    }
}

#[derive(Clone, Debug)]
pub enum GenJobStatus {
    Pending,
    Running {
        progress_pct: Option<f64>,
    },
    Succeeded {
        download_url: String,
        width: Option<u32>,
        height: Option<u32>,
        duration_s: Option<f64>,
        sha256: Option<String>,
        seed: Option<u64>,
    },
    Failed {
        code: String,
        message: String,
        retryable: bool,
    },
    Cancelled,
}

#[derive(Clone, Debug)]
pub struct GeneratedAsset {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyntheticProvenance {
    pub synthetic_media: bool,
    pub provider: String,
    pub model: String,
    pub prompt_hash: String,
    pub mode: String,
    pub resolution: String,
    pub draft_job_id: Option<String>,
    pub seed: Option<u64>,
    pub generated_at: String,
}

impl SyntheticProvenance {
    pub fn from_request(
        req: &VideoGenRequest,
        draft_job_id: Option<String>,
        seed: Option<u64>,
        generated_at: String,
    ) -> Self {
        Self {
            synthetic_media: true,
            provider: req.adapter.clone(),
            model: req.model.clone(),
            prompt_hash: req.prompt_hash(),
            mode: req.mode.as_str().to_string(),
            resolution: req.resolution.as_str().to_string(),
            draft_job_id,
            seed: seed.or(req.continuity.seed),
            generated_at,
        }
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("synthetic_media", Json::from(self.synthetic_media)),
            ("provider", Json::string(&self.provider)),
            ("model", Json::string(&self.model)),
            ("prompt_hash", Json::string(&self.prompt_hash)),
            ("mode", Json::string(&self.mode)),
            ("resolution", Json::string(&self.resolution)),
            ("draft_job_id", Json::from(self.draft_job_id.clone())),
            ("seed", Json::from(self.seed)),
            ("generated_at", Json::string(&self.generated_at)),
        ])
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoGenErrorKind {
    RateLimited { retry_after_s: Option<u64> },
    SpendCapExceeded,
    ConfirmationRequired,
    AuthRequired,
    HardNoBlocked,
    SsrfBlocked,
    Timeout,
    Cancelled,
    Transient,
    Permanent,
    InvalidRequest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoGenError {
    pub kind: VideoGenErrorKind,
    pub code: String,
    pub message: String,
}

impl VideoGenError {
    pub fn new(kind: VideoGenErrorKind, code: &str, message: impl Into<String>) -> Self {
        Self {
            kind,
            code: code.to_string(),
            message: message.into(),
        }
    }

    pub fn invalid(code: &str, message: impl Into<String>) -> Self {
        Self::new(VideoGenErrorKind::InvalidRequest, code, message)
    }

    pub fn http_status(&self) -> u16 {
        match self.kind {
            VideoGenErrorKind::SpendCapExceeded => 402,
            VideoGenErrorKind::ConfirmationRequired | VideoGenErrorKind::HardNoBlocked => 409,
            VideoGenErrorKind::RateLimited { .. } => 429,
            VideoGenErrorKind::AuthRequired => 401,
            VideoGenErrorKind::InvalidRequest | VideoGenErrorKind::SsrfBlocked => 400,
            VideoGenErrorKind::Timeout => 504,
            VideoGenErrorKind::Cancelled => 499,
            VideoGenErrorKind::Transient => 502,
            VideoGenErrorKind::Permanent => 422,
        }
    }

    pub fn to_route_error(&self) -> RouteError {
        (self.http_status(), self.code.clone(), self.message.clone())
    }
}
