mod support;

use hutch_tui::app::{Overlay, Screen};
use support::t3::*;
use support::t5::*;

/// A Search hit must open the file that was highlighted, not whatever now sits
/// at the same position. Opening Files reloads the list from disk, so a file
/// that lands (or goes) between the search and Enter shifts every position.
#[test]
fn a_search_hit_opens_the_same_file_after_the_list_changes() {
    let (mut app, _rx) = wired(keyboard_app());
    write_drafts_fixture(&app.app_data);
    app.open_search();
    app.work.search_query = "Overnight".into();
    app.refresh_search();
    // Another deliverable arrives before Enter: newer, and sorting first by name.
    let drafts = app.app_data.join("drafts");
    let original = std::fs::read_to_string(drafts.join("draft-run-1.meta.json")).expect("meta");
    let arrived = original
        .replace("draft-run-1", "aaa-arrived")
        .replace("Overnight review.md", "Aaa arrived.md")
        .replace("2026-12-15T22:35:05Z", "2026-12-16T09:00:00Z");
    std::fs::write(drafts.join("aaa-arrived.meta.json"), arrived).expect("new deliverable");
    app.activate_search();
    assert_eq!(app.screen, Screen::Files);
    assert_eq!(
        app.work.deliverables[0].id, "aaa-arrived",
        "the new file shifted the list, or this test proves nothing"
    );
    let Overlay::Deliverable { index, .. } = app.overlay else {
        panic!("a deliverable should be open: {:?}", app.overlay);
    };
    assert_eq!(app.work.deliverables[index].id, "draft-run-1");
}

#[test]
fn a_search_hit_for_a_file_that_is_gone_says_so() {
    let (mut app, _rx) = wired(keyboard_app());
    write_drafts_fixture(&app.app_data);
    app.open_search();
    app.work.search_query = "Overnight".into();
    app.refresh_search();
    std::fs::remove_file(app.app_data.join("drafts/draft-run-1.meta.json")).expect("remove");
    app.activate_search();
    assert!(!matches!(app.overlay, Overlay::Deliverable { .. }));
    assert!(
        app.notice.as_deref().unwrap_or("").contains("no longer"),
        "{:?}",
        app.notice
    );
}
