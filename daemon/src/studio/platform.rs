//! Per-platform publishing constraints for Creator Studio. Validation runs
//! locally before an item may move to review or be scheduled, and again before
//! any adapter call. Character counts use Unicode scalar values; duration and
//! file-size limits are exact integers from the item media metadata.

use crate::json::Json;

mod spec;
mod validate;

pub use spec::PlatformSpec;
pub use validate::{
    THUMBNAIL_MAX_BYTES, Violation, extension, thumbnail_format_ok, validate_item, violations_json,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdapterKind {
    YouTube,
    Instagram,
    TikTok,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aspect {
    Landscape16x9,
    Vertical9x16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    YouTubeLong,
    YouTubeShort,
    InstagramReel,
    InstagramCarousel,
    InstagramImage,
    TikTokVideo,
    TikTokCarousel,
    XPost,
    LinkedInPost,
    BlueskyPost,
}

impl Platform {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value.trim().to_ascii_lowercase().as_str() {
            "youtube_long" | "youtube" => Self::YouTubeLong,
            "youtube_short" => Self::YouTubeShort,
            "instagram_reel" | "instagram" => Self::InstagramReel,
            "instagram_carousel" => Self::InstagramCarousel,
            "instagram_image" | "instagram_single_image" | "single_image" => Self::InstagramImage,
            "tiktok_video" | "tiktok" => Self::TikTokVideo,
            "tiktok_carousel" => Self::TikTokCarousel,
            "x_post" | "x" => Self::XPost,
            "linkedin_post" | "linkedin" => Self::LinkedInPost,
            "bluesky_post" | "bluesky" => Self::BlueskyPost,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::YouTubeLong => "youtube_long",
            Self::YouTubeShort => "youtube_short",
            Self::InstagramReel => "instagram_reel",
            Self::InstagramCarousel => "instagram_carousel",
            Self::InstagramImage => "instagram_image",
            Self::TikTokVideo => "tiktok_video",
            Self::TikTokCarousel => "tiktok_carousel",
            Self::XPost => "x_post",
            Self::LinkedInPost => "linkedin_post",
            Self::BlueskyPost => "bluesky_post",
        }
    }
}

pub fn platforms_json() -> Json {
    let all = [
        Platform::YouTubeLong,
        Platform::YouTubeShort,
        Platform::InstagramReel,
        Platform::InstagramCarousel,
        Platform::InstagramImage,
        Platform::TikTokVideo,
        Platform::TikTokCarousel,
        Platform::XPost,
        Platform::LinkedInPost,
        Platform::BlueskyPost,
    ];
    Json::Array(
        all.into_iter()
            .map(|platform| {
                let spec = platform.spec();
                Json::object(vec![
                    ("platform", Json::string(spec.name)),
                    (
                        "adapter",
                        Json::string(match spec.adapter {
                            AdapterKind::YouTube => "youtube",
                            AdapterKind::Instagram => "instagram",
                            AdapterKind::TikTok => "tiktok",
                            AdapterKind::Text => "text_export_only",
                        }),
                    ),
                    ("video_required", Json::from(spec.video_required)),
                    ("title_max", Json::from(spec.title_max.map(|v| v as u64))),
                    ("text_max", Json::from(spec.text_max.map(|v| v as u64))),
                    (
                        "thread_item_max",
                        Json::from(spec.thread_item_max.map(|v| v as u64)),
                    ),
                    ("max_thread_items", Json::from(spec.max_thread_items)),
                    ("max_hashtags", Json::from(spec.max_hashtags)),
                    ("min_duration_us", Json::from(spec.min_duration_us)),
                    ("max_duration_us", Json::from(spec.max_duration_us)),
                    ("max_file_bytes", Json::from(spec.max_file_bytes)),
                    ("min_slides", Json::from(spec.min_slides)),
                    ("max_slides", Json::from(spec.max_slides)),
                    (
                        "slide_formats",
                        Json::Array(
                            spec.slide_formats
                                .iter()
                                .map(|f| Json::string(*f))
                                .collect(),
                        ),
                    ),
                    ("safe_zone", Json::string(spec.safe_zone)),
                ])
            })
            .collect(),
    )
}
