//! Platform safe-zone margin calculation and caption overlap detection.

use serde::{Deserialize, Serialize};

use crate::captions::Cue;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SafeZoneMargins {
    pub preset: String,
    pub top_px: u32,
    pub bottom_px: u32,
    pub left_px: u32,
    pub right_px: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SafeZoneViolation {
    pub at_us: u64,
    pub edge: String,
    pub overlap_px: u32,
    pub detail: String,
}

pub fn margins_for(preset: &str, width: u32, height: u32) -> Option<SafeZoneMargins> {
    let (ref_w, ref_h, top, bottom, left, right) = match preset.trim().to_ascii_lowercase().as_str()
    {
        "none" | "" => return None,
        "youtube_long" => (1920.0, 1080.0, 54.0, 54.0, 96.0, 96.0),
        "youtube_short" => (1080.0, 1920.0, 288.0, 672.0, 48.0, 192.0),
        "instagram_reel" => (1080.0, 1920.0, 269.0, 672.0, 65.0, 192.0),
        "tiktok" => (1080.0, 1920.0, 240.0, 660.0, 120.0, 205.0),
        "vertical_universal" => (1080.0, 1920.0, 288.0, 672.0, 120.0, 205.0),
        _ => return None,
    };
    let sx = (width as f64) / ref_w;
    let sy = (height as f64) / ref_h;
    Some(SafeZoneMargins {
        preset: preset.to_string(),
        top_px: (top * sy).round() as u32,
        bottom_px: (bottom * sy).round() as u32,
        left_px: (left * sx).round() as u32,
        right_px: (right * sx).round() as u32,
    })
}

pub fn check_caption_overlap(
    preset: &str,
    width: u32,
    height: u32,
    margin_v: u32,
    font_size: Option<u32>,
    cues: &[Cue],
) -> Vec<SafeZoneViolation> {
    let Some(margins) = margins_for(preset, width, height) else {
        return Vec::new();
    };
    if cues.is_empty() {
        return Vec::new();
    }
    let resolved_font = font_size.unwrap_or_else(|| (height / 14).clamp(16, 72));
    let mut violations = Vec::new();
    for cue in cues {
        if let Some(v) = check_single_cue(&margins, width, height, margin_v, resolved_font, cue) {
            violations.push(v);
            break;
        }
    }
    violations
}

fn check_single_cue(
    margins: &SafeZoneMargins,
    width: u32,
    height: u32,
    margin_v: u32,
    resolved_font: u32,
    cue: &Cue,
) -> Option<SafeZoneViolation> {
    let lines = cue.text.lines().count().max(1) as u32;
    let max_chars = cue
        .text
        .lines()
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(0) as u32;
    let text_w = (max_chars as f64 * resolved_font as f64 * 0.56)
        .round()
        .min(width as f64) as u32;
    let text_h = (lines * resolved_font * 5) / 4;
    let left = width.saturating_sub(text_w) / 2;
    let right = width.saturating_sub(left.saturating_add(text_w));
    let bottom = margin_v;
    let top = height.saturating_sub(bottom.saturating_add(text_h));
    let edges = [
        ("bottom", bottom, margins.bottom_px),
        ("top", top, margins.top_px),
        ("right", right, margins.right_px),
        ("left", left, margins.left_px),
    ];
    for (edge, actual, required) in edges {
        if actual < required {
            let overlap = required - actual;
            return Some(SafeZoneViolation {
                at_us: cue.start_us,
                edge: edge.to_string(),
                overlap_px: overlap,
                detail: format!(
                    "caption {edge} edge ({actual}px) overlaps {} {edge} safe zone ({required}px) by {overlap}px",
                    margins.preset
                ),
            });
        }
    }
    None
}
