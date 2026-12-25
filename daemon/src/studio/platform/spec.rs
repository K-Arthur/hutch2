//! Static per-platform constraint table matching the Creator Studio ADR.

use super::{AdapterKind, Aspect, Platform};

#[derive(Clone, Copy, Debug)]
pub struct PlatformSpec {
    pub name: &'static str,
    pub adapter: AdapterKind,
    pub video_required: bool,
    pub min_duration_us: u64,
    pub max_duration_us: u64,
    pub aspect: Option<Aspect>,
    pub max_file_bytes: u64,
    pub title_max: Option<usize>,
    pub text_max: Option<usize>,
    pub thread_item_max: Option<usize>,
    pub max_thread_items: usize,
    pub max_hashtags: usize,
    pub min_slides: usize,
    pub max_slides: usize,
    pub slide_formats: &'static [&'static str],
    pub safe_zone: &'static str,
}

const IMAGE_FORMATS_IG: &[&str] = &["jpg", "jpeg", "webp", "png"];
const IMAGE_FORMATS_TT: &[&str] = &["jpg", "jpeg", "webp"];
const IMAGE_FORMATS_IG_SINGLE: &[&str] = &["jpg", "jpeg", "png"];
const GB: u64 = 1024 * 1024 * 1024;
const MB: u64 = 1024 * 1024;

const YOUTUBELONG: PlatformSpec = PlatformSpec {
    name: "youtube_long",
    adapter: AdapterKind::YouTube,
    video_required: true,
    min_duration_us: 1_000_000,
    max_duration_us: 43_200_000_000,
    aspect: Some(Aspect::Landscape16x9),
    max_file_bytes: 128 * GB,
    title_max: Some(100),
    text_max: Some(5000),
    thread_item_max: None,
    max_thread_items: 0,
    max_hashtags: 50,
    min_slides: 0,
    max_slides: 0,
    slide_formats: &[],
    safe_zone: "16:9 title-safe 5% (54/54/96/96 at 1080p)",
};

const YOUTUBESHORT: PlatformSpec = PlatformSpec {
    name: "youtube_short",
    adapter: AdapterKind::YouTube,
    video_required: true,
    min_duration_us: 1_000_000,
    max_duration_us: 180_000_000,
    aspect: Some(Aspect::Vertical9x16),
    max_file_bytes: 128 * GB,
    title_max: Some(100),
    text_max: Some(5000),
    thread_item_max: None,
    max_thread_items: 0,
    max_hashtags: 50,
    min_slides: 0,
    max_slides: 0,
    slide_formats: &[],
    safe_zone: "youtube_short 288/672/48/192",
};

const INSTAGRAMREEL: PlatformSpec = PlatformSpec {
    name: "instagram_reel",
    adapter: AdapterKind::Instagram,
    video_required: true,
    min_duration_us: 3_000_000,
    max_duration_us: 900_000_000,
    aspect: Some(Aspect::Vertical9x16),
    max_file_bytes: 300 * MB,
    title_max: None,
    text_max: Some(2200),
    thread_item_max: None,
    max_thread_items: 0,
    max_hashtags: 30,
    min_slides: 0,
    max_slides: 0,
    slide_formats: &[],
    safe_zone: "instagram_reel 269/672/65/192",
};

const INSTAGRAMCAROUSEL: PlatformSpec = PlatformSpec {
    name: "instagram_carousel",
    adapter: AdapterKind::Instagram,
    video_required: false,
    min_duration_us: 0,
    max_duration_us: 0,
    aspect: None,
    max_file_bytes: 8 * MB,
    title_max: None,
    text_max: Some(2200),
    thread_item_max: None,
    max_thread_items: 0,
    max_hashtags: 30,
    min_slides: 2,
    max_slides: 10,
    slide_formats: IMAGE_FORMATS_IG,
    safe_zone: "instagram_reel 269/672/65/192",
};

const INSTAGRAMIMAGE: PlatformSpec = PlatformSpec {
    name: "instagram_image",
    adapter: AdapterKind::Instagram,
    video_required: false,
    min_duration_us: 0,
    max_duration_us: 0,
    aspect: None,
    max_file_bytes: 8 * MB,
    title_max: None,
    text_max: Some(2200),
    thread_item_max: None,
    max_thread_items: 0,
    max_hashtags: 30,
    min_slides: 1,
    max_slides: 1,
    slide_formats: IMAGE_FORMATS_IG_SINGLE,
    safe_zone: "instagram_feed 4:5 centre-safe",
};

const TIKTOKVIDEO: PlatformSpec = PlatformSpec {
    name: "tiktok_video",
    adapter: AdapterKind::TikTok,
    video_required: true,
    min_duration_us: 3_000_000,
    max_duration_us: 600_000_000,
    aspect: Some(Aspect::Vertical9x16),
    max_file_bytes: 500 * MB,
    title_max: None,
    text_max: Some(2200),
    thread_item_max: None,
    max_thread_items: 0,
    max_hashtags: 30,
    min_slides: 0,
    max_slides: 0,
    slide_formats: &[],
    safe_zone: "tiktok 240/660/120/205",
};

const TIKTOKCAROUSEL: PlatformSpec = PlatformSpec {
    name: "tiktok_carousel",
    adapter: AdapterKind::TikTok,
    video_required: false,
    min_duration_us: 0,
    max_duration_us: 0,
    aspect: None,
    max_file_bytes: 20 * MB,
    title_max: None,
    text_max: Some(2200),
    thread_item_max: None,
    max_thread_items: 0,
    max_hashtags: 30,
    min_slides: 1,
    max_slides: 35,
    slide_formats: IMAGE_FORMATS_TT,
    safe_zone: "tiktok 240/660/120/205",
};

const XPOST: PlatformSpec = PlatformSpec {
    name: "x_post",
    adapter: AdapterKind::Text,
    video_required: false,
    min_duration_us: 0,
    max_duration_us: 140_000_000,
    aspect: None,
    max_file_bytes: 512 * MB,
    title_max: None,
    text_max: Some(280),
    thread_item_max: Some(280),
    max_thread_items: 25,
    max_hashtags: 10,
    min_slides: 0,
    max_slides: 4,
    slide_formats: IMAGE_FORMATS_IG,
    safe_zone: "none (text-first platform)",
};

const LINKEDINPOST: PlatformSpec = PlatformSpec {
    name: "linkedin_post",
    adapter: AdapterKind::Text,
    video_required: false,
    min_duration_us: 0,
    max_duration_us: 900_000_000,
    aspect: None,
    max_file_bytes: 5 * GB,
    title_max: None,
    text_max: Some(3000),
    thread_item_max: Some(3000),
    max_thread_items: 1,
    max_hashtags: 30,
    min_slides: 0,
    max_slides: 9,
    slide_formats: IMAGE_FORMATS_IG,
    safe_zone: "none (text-first platform)",
};

const BLUESKYPOST: PlatformSpec = PlatformSpec {
    name: "bluesky_post",
    adapter: AdapterKind::Text,
    video_required: false,
    min_duration_us: 0,
    max_duration_us: 60_000_000,
    aspect: None,
    max_file_bytes: 100 * MB,
    title_max: None,
    text_max: Some(300),
    thread_item_max: Some(300),
    max_thread_items: 25,
    max_hashtags: 10,
    min_slides: 0,
    max_slides: 4,
    slide_formats: IMAGE_FORMATS_IG,
    safe_zone: "none (text-first platform)",
};

impl Platform {
    pub fn spec(self) -> PlatformSpec {
        match self {
            Self::YouTubeLong => YOUTUBELONG,
            Self::YouTubeShort => YOUTUBESHORT,
            Self::InstagramReel => INSTAGRAMREEL,
            Self::InstagramCarousel => INSTAGRAMCAROUSEL,
            Self::InstagramImage => INSTAGRAMIMAGE,
            Self::TikTokVideo => TIKTOKVIDEO,
            Self::TikTokCarousel => TIKTOKCAROUSEL,
            Self::XPost => XPOST,
            Self::LinkedInPost => LINKEDINPOST,
            Self::BlueskyPost => BLUESKYPOST,
        }
    }
}
