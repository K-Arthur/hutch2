//! Media-provider capability names and states.
//!
//! Every operation is declared explicitly per provider. `Supported` means a
//! wired adapter implements the route; `Conditional` means the provider
//! delegates the operation to a user-selected model or ComfyUI workflow that
//! Hutch cannot verify without a live check; `Unverified` means the provider
//! documents the capability but Hutch has not wired or verified it; everything
//! else is `Unsupported`. Unknown is never presented as supported.

use crate::json::Json;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MediaCapability {
    // Image
    ImageGeneration,
    ImageEditing,
    ImageVariations,
    ImageUnderstanding,
    ImageReferenceInputs,
    // Video
    VideoTextToVideo,
    VideoImageToVideo,
    VideoUnderstanding,
    VideoExtension,
    VideoEditing,
    VideoDurationControl,
    VideoResolutionControl,
    VideoAspectRatioControl,
    // Audio and speech
    SpeechRecognition,
    Transcription,
    SpeechSynthesis,
    VoiceSelection,
    AudioStreaming,
    RealtimeSpeech,
    SpeakerControl,
    LanguageControl,
    // Music
    MusicGeneration,
    MusicDurationControl,
    MusicStyleControl,
    MusicInstrumentalControl,
    MusicVocalControl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaCategory {
    Image,
    Video,
    Speech,
    Music,
}

impl MediaCategory {
    pub const ALL: [Self; 4] = [Self::Image, Self::Video, Self::Speech, Self::Music];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Video => "video",
            Self::Speech => "speech",
            Self::Music => "music",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|category| category.as_str() == value.trim())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapabilityState {
    Supported,
    Conditional,
    Unverified,
    Unsupported,
}

impl CapabilityState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Supported => "supported",
            Self::Conditional => "conditional",
            Self::Unverified => "unverified",
            Self::Unsupported => "unsupported",
        }
    }

    pub fn is_selectable(self) -> bool {
        matches!(self, Self::Supported | Self::Conditional)
    }
}

impl MediaCapability {
    pub const ALL: [MediaCapability; 26] = [
        Self::ImageGeneration,
        Self::ImageEditing,
        Self::ImageVariations,
        Self::ImageUnderstanding,
        Self::ImageReferenceInputs,
        Self::VideoTextToVideo,
        Self::VideoImageToVideo,
        Self::VideoUnderstanding,
        Self::VideoExtension,
        Self::VideoEditing,
        Self::VideoDurationControl,
        Self::VideoResolutionControl,
        Self::VideoAspectRatioControl,
        Self::SpeechRecognition,
        Self::Transcription,
        Self::SpeechSynthesis,
        Self::VoiceSelection,
        Self::AudioStreaming,
        Self::RealtimeSpeech,
        Self::SpeakerControl,
        Self::LanguageControl,
        Self::MusicGeneration,
        Self::MusicDurationControl,
        Self::MusicStyleControl,
        Self::MusicInstrumentalControl,
        Self::MusicVocalControl,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ImageGeneration => "image_generation",
            Self::ImageEditing => "image_editing",
            Self::ImageVariations => "image_variations",
            Self::ImageUnderstanding => "image_understanding",
            Self::ImageReferenceInputs => "image_reference_inputs",
            Self::VideoTextToVideo => "video_text_to_video",
            Self::VideoImageToVideo => "video_image_to_video",
            Self::VideoUnderstanding => "video_understanding",
            Self::VideoExtension => "video_extension",
            Self::VideoEditing => "video_editing",
            Self::VideoDurationControl => "video_duration_control",
            Self::VideoResolutionControl => "video_resolution_control",
            Self::VideoAspectRatioControl => "video_aspect_ratio_control",
            Self::SpeechRecognition => "speech_recognition",
            Self::Transcription => "transcription",
            Self::SpeechSynthesis => "speech_synthesis",
            Self::VoiceSelection => "voice_selection",
            Self::AudioStreaming => "audio_streaming",
            Self::RealtimeSpeech => "realtime_speech",
            Self::SpeakerControl => "speaker_control",
            Self::LanguageControl => "language_control",
            Self::MusicGeneration => "music_generation",
            Self::MusicDurationControl => "music_duration_control",
            Self::MusicStyleControl => "music_style_control",
            Self::MusicInstrumentalControl => "music_instrumental_control",
            Self::MusicVocalControl => "music_vocal_control",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|capability| capability.as_str() == value.trim())
    }
}

/// Capability state lookup over one provider's declared slices.
pub fn state_of(
    supported: &[MediaCapability],
    conditional: &[MediaCapability],
    unverified: &[MediaCapability],
    capability: MediaCapability,
) -> CapabilityState {
    if supported.contains(&capability) {
        CapabilityState::Supported
    } else if conditional.contains(&capability) {
        CapabilityState::Conditional
    } else if unverified.contains(&capability) {
        CapabilityState::Unverified
    } else {
        CapabilityState::Unsupported
    }
}

/// Every capability name with its explicit state for one provider.
pub fn matrix_json(
    supported: &[MediaCapability],
    conditional: &[MediaCapability],
    unverified: &[MediaCapability],
) -> Json {
    Json::Object(
        MediaCapability::ALL
            .into_iter()
            .map(|capability| {
                (
                    capability.as_str().to_string(),
                    Json::string(state_of(supported, conditional, unverified, capability).as_str()),
                )
            })
            .collect(),
    )
}

pub fn names_json(items: &[MediaCapability]) -> Json {
    Json::Array(
        items
            .iter()
            .map(|capability| Json::string(capability.as_str()))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_names_are_unique_and_round_trip() {
        let mut names: Vec<&str> = MediaCapability::ALL.iter().map(|c| c.as_str()).collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count);
        for capability in MediaCapability::ALL {
            assert_eq!(
                MediaCapability::parse(capability.as_str()),
                Some(capability)
            );
        }
    }

    #[test]
    fn states_never_promote_unknown_to_supported() {
        assert_eq!(
            state_of(
                &[MediaCapability::ImageGeneration],
                &[],
                &[],
                MediaCapability::ImageEditing
            ),
            CapabilityState::Unsupported
        );
        assert_eq!(
            state_of(
                &[],
                &[MediaCapability::VideoImageToVideo],
                &[],
                MediaCapability::VideoImageToVideo
            ),
            CapabilityState::Conditional
        );
        assert!(!CapabilityState::Unverified.is_selectable());
    }
}
