mod support;

use hutch_tui::app::Overlay;
use support::t3::*;
use support::*;

/// The compact help page opens with "Keyboard  current screen and global keys".
/// The section of keys that work everywhere must not be headed "Keyboard"
/// again further down.
#[test]
fn the_compact_help_page_names_the_keyboard_once() {
    let mut title_rows = 0;
    let mut bare_heading_rows = 0;
    for scroll in 0..80 {
        let mut app = keyboard_app();
        app.open_chat("main");
        app.overlay = Overlay::Help;
        app.work.help_scroll = scroll;
        let frame = text(&hutch_tui::ui::render(&app, 80, 24));
        for row in frame.lines() {
            let inner = row.trim().trim_matches('│').trim();
            if scroll == 0 && inner.starts_with("Keyboard  current screen") {
                title_rows += 1;
            }
            if inner == "Keyboard" {
                bare_heading_rows += 1;
            }
        }
    }
    assert_eq!(title_rows, 1, "the page title is missing");
    assert_eq!(bare_heading_rows, 0, "a section repeats the page title");
}
