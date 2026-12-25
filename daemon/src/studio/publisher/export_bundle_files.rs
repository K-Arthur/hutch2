//! Checklist markdown and SHA-256 manifest helpers for local Export Bundles.

use std::fs;
use std::path::Path;

use crate::sha256::sha256_file;
use crate::studio::platform::Platform;
use crate::studio::util::{RouteError, error};

pub(super) fn checklist(platform: &str, parsed: Option<Platform>, synthetic: bool) -> String {
    let mut lines = vec![
        format!("# Export checklist · {platform}"),
        String::new(),
        "- [ ] Open copy.txt and paste the title, caption, hashtags and chapters.".to_string(),
        "- [ ] Upload video.mp4 (or slide-*.jpg in order) from this folder.".to_string(),
        "- [ ] Attach cover image when the platform allows a custom cover.".to_string(),
        "- [ ] Paste captions.srt when the platform supports uploaded captions.".to_string(),
        "- [ ] Confirm privacy and interaction settings before posting.".to_string(),
    ];
    if synthetic {
        lines.push(
            "- [ ] REQUIRED: Enable the platform's Altered or Synthetic / AI-generated content disclosure before posting."
                .to_string(),
        );
    }
    if let Some(platform) = parsed {
        lines.push(format!(
            "- [ ] Keep overlays inside the safe zone: {}.",
            platform.spec().safe_zone
        ));
    }
    if matches!(platform, "tiktok_video" | "tiktok_carousel") {
        lines.push(
            "- [ ] TikTok: add trending audio and review the draft in the app before posting."
                .to_string(),
        );
    }
    if matches!(
        platform,
        "instagram_reel" | "instagram_carousel" | "instagram_image"
    ) {
        lines.push("- [ ] Instagram: check the 3:4 profile-grid crop and cover text.".to_string());
    }
    lines.push(String::new());
    lines.push("This bundle was generated locally by Hutch; nothing was uploaded.".to_string());
    format!("{}\n", lines.join("\n"))
}

pub(super) fn write_manifest(bundle_dir: &Path, files: &[String]) -> Result<(), RouteError> {
    let mut lines = Vec::new();
    for name in files {
        let digest = sha256_file(&bundle_dir.join(name))
            .map_err(|err| error(500, "export_failed", format!("cannot hash {name}: {err}")))?;
        lines.push(format!("{digest}  {name}"));
    }
    fs::write(
        bundle_dir.join("manifest.sha256"),
        format!("{}\n", lines.join("\n")),
    )
    .map_err(|err| {
        error(
            500,
            "export_failed",
            format!("cannot write manifest: {err}"),
        )
    })
}
