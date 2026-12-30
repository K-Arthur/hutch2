//! Generation request types, operation capabilities, limits and validation.
//!
//! Every request names an explicit provider and model (except workflow-driven
//! ComfyUI), is validated against the provider's declared capability state and
//! only accepts local workspace inputs. No provider URLs are accepted as input.

use crate::json::Json;
use crate::media::providers::MediaCapability;

pub const MAX_PROMPT_CHARS: usize = 8_000;
pub const MAX_VIDEO_DURATION_S: u64 = 30;
pub const MAX_MUSIC_DURATION_MS: u64 = 300_000;
pub const MAX_REFERENCE_IMAGES: usize = 4;
pub const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_AUDIO_BYTES: usize = 25 * 1024 * 1024;
pub const MAX_VIDEO_BYTES: usize = 200 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    ImageGenerate,
    ImageEdit,
    ImageVariations,
    ImageUnderstand,
    VideoTextToVideo,
    VideoImageToVideo,
    VideoExtend,
    VideoEdit,
    VideoUnderstand,
    SpeechRecognize,
    Transcribe,
    Speak,
    MusicGenerate,
}

impl Operation {
    pub const ALL: [Operation; 13] = [
        Self::ImageGenerate,
        Self::ImageEdit,
        Self::ImageVariations,
        Self::ImageUnderstand,
        Self::VideoTextToVideo,
        Self::VideoImageToVideo,
        Self::VideoExtend,
        Self::VideoEdit,
        Self::VideoUnderstand,
        Self::SpeechRecognize,
        Self::Transcribe,
        Self::Speak,
        Self::MusicGenerate,
    ];

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|operation| operation.as_str() == value.trim())
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ImageGenerate => "image_generate",
            Self::ImageEdit => "image_edit",
            Self::ImageVariations => "image_variations",
            Self::ImageUnderstand => "image_understand",
            Self::VideoTextToVideo => "video_text_to_video",
            Self::VideoImageToVideo => "video_image_to_video",
            Self::VideoExtend => "video_extend",
            Self::VideoEdit => "video_edit",
            Self::VideoUnderstand => "video_understand",
            Self::SpeechRecognize => "speech_recognize",
            Self::Transcribe => "transcribe",
            Self::Speak => "speak",
            Self::MusicGenerate => "music_generate",
        }
    }

    pub fn capability(self) -> MediaCapability {
        match self {
            Self::ImageGenerate => MediaCapability::ImageGeneration,
            Self::ImageEdit => MediaCapability::ImageEditing,
            Self::ImageVariations => MediaCapability::ImageVariations,
            Self::ImageUnderstand => MediaCapability::ImageUnderstanding,
            Self::VideoTextToVideo => MediaCapability::VideoTextToVideo,
            Self::VideoImageToVideo => MediaCapability::VideoImageToVideo,
            Self::VideoExtend => MediaCapability::VideoExtension,
            Self::VideoEdit => MediaCapability::VideoEditing,
            Self::VideoUnderstand => MediaCapability::VideoUnderstanding,
            Self::SpeechRecognize => MediaCapability::SpeechRecognition,
            Self::Transcribe => MediaCapability::Transcription,
            Self::Speak => MediaCapability::SpeechSynthesis,
            Self::MusicGenerate => MediaCapability::MusicGeneration,
        }
    }

    pub fn role(self) -> &'static str {
        match self {
            Self::ImageGenerate
            | Self::ImageEdit
            | Self::ImageVariations
            | Self::ImageUnderstand => "image",
            Self::VideoTextToVideo
            | Self::VideoImageToVideo
            | Self::VideoExtend
            | Self::VideoEdit
            | Self::VideoUnderstand => "video",
            Self::SpeechRecognize | Self::Transcribe => "transcription",
            Self::Speak => "speech",
            Self::MusicGenerate => "music",
        }
    }

    pub fn output_kind(self) -> OutputKind {
        match self {
            Self::ImageGenerate | Self::ImageEdit | Self::ImageVariations => OutputKind::Image,
            Self::VideoTextToVideo
            | Self::VideoImageToVideo
            | Self::VideoExtend
            | Self::VideoEdit => OutputKind::Video,
            Self::Speak | Self::MusicGenerate | Self::Transcribe | Self::SpeechRecognize => {
                OutputKind::Audio
            }
            Self::ImageUnderstand | Self::VideoUnderstand => OutputKind::Text,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputKind {
    Image,
    Video,
    Audio,
    Text,
}

impl OutputKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Text => "text",
        }
    }

    pub fn max_download_bytes(self) -> u64 {
        match self {
            Self::Image => 64 * 1024 * 1024,
            Self::Video => 512 * 1024 * 1024,
            Self::Audio => 128 * 1024 * 1024,
            Self::Text => 2 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LocalInput {
    pub relative: String,
    pub bytes: Vec<u8>,
    pub mime: String,
    pub extension: String,
}

#[derive(Clone, Debug)]
pub struct GenerationRequest {
    pub provider: String,
    pub account_id: Option<String>,
    pub operation: Operation,
    pub model: Option<String>,
    pub prompt: String,
    pub duration_s: Option<u64>,
    pub resolution: Option<String>,
    pub aspect_ratio: Option<String>,
    pub voice: Option<String>,
    pub language: Option<String>,
    pub speakers: Option<u8>,
    pub diarize: bool,
    pub style: Option<String>,
    pub instrumental: Option<bool>,
    pub vocal: Option<String>,
    pub workflow: Option<Json>,
    pub input_image: Option<LocalInput>,
    pub reference_images: Vec<LocalInput>,
    pub first_frame: Option<LocalInput>,
    pub last_frame: Option<LocalInput>,
    pub input_video: Option<LocalInput>,
    pub audio: Option<LocalInput>,
    pub seed: Option<u64>,
    pub confirm_billable: bool,
    pub idempotency_key: Option<String>,
}

mod request;
pub use request::parse_request;
