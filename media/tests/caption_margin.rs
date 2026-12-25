//! The ASS bottom margin must reach the platform safe zones: 672 px on a
//! 1080x1920 Shorts/Reels canvas and 660 px for TikTok.

use hutch_media::captions::{self, CaptionStyle, Cue};

fn cue() -> Vec<Cue> {
    vec![Cue {
        id: "c1".to_string(),
        start_us: 0,
        end_us: 1_000_000,
        text: "Three small fixes".to_string(),
        words: Vec::new(),
    }]
}

fn margin_v(ass: &str) -> u32 {
    let style = ass
        .lines()
        .find(|line| line.starts_with("Style: Default"))
        .expect("style line");
    style
        .split(',')
        .nth(21)
        .and_then(|field| field.parse().ok())
        .expect("MarginV field")
}

fn render(margin: u32, height: u32) -> u32 {
    let style = CaptionStyle {
        margin_v: margin,
        ..CaptionStyle::default()
    };
    margin_v(&captions::to_ass(&cue(), height * 9 / 16, height, &style))
}

#[test]
fn a_safe_zone_margin_is_honoured_on_a_vertical_canvas() {
    assert_eq!(render(672, 1920), 672, "Shorts and Reels bottom chrome");
    assert_eq!(render(660, 1920), 660, "TikTok bottom chrome");
}

#[test]
fn the_margin_is_still_bounded_by_two_fifths_of_the_canvas() {
    assert_eq!(render(5000, 1920), 768);
    assert_eq!(render(5000, 480), 192);
}

#[test]
fn the_default_margin_and_the_lower_bound_are_unchanged() {
    assert_eq!(render(CaptionStyle::default().margin_v, 1920), 24);
    assert_eq!(render(0, 1920), 4);
}
