//! The routine editor's calls against a running daemon (run with --ignored).
//! Start `hutch-daemon serve` with the pinned ZeroClaw and an assistant
//! `alpha`, then set HUTCH_TUI_LIVE_PORT and HUTCH_TUI_LIVE_TOKEN.

use hutch_tui::api_routines::{fetch_routine_files, preview_routine, save_routine};
use hutch_tui::api_work::change_key;
use hutch_tui::channel::DaemonClient;
use hutch_tui::work::routines::RoutineEdit;

fn client() -> DaemonClient {
    let port = std::env::var("HUTCH_TUI_LIVE_PORT")
        .expect("HUTCH_TUI_LIVE_PORT")
        .parse()
        .expect("port");
    let token = std::env::var("HUTCH_TUI_LIVE_TOKEN").expect("HUTCH_TUI_LIVE_TOKEN");
    DaemonClient::new("127.0.0.1", port, token)
}

#[test]
#[ignore = "needs a running daemon: see the file comment"]
fn a_routine_made_and_edited_in_the_editor_is_saved_by_the_daemon() {
    let client = client();
    let mut edit = RoutineEdit::new("alpha");
    edit.id = "editor-check".into();
    edit.name = "Editor check".into();
    edit.cycle_kind(1);
    edit.first = "0 7 * * 1-5".into();
    edit.second = "America/Edmonton".into();
    edit.instruction = "Say hello.".into();
    let body = edit.body(None).expect("body");
    let preview = preview_routine(&client, &body).expect("preview");
    assert_eq!(preview["valid"], true, "{preview}");
    assert_eq!(
        preview["next"].as_array().map(Vec::len),
        Some(5),
        "{preview}"
    );
    let key = change_key("routine-save", "editor-check");
    save_routine(&client, "editor-check", true, &body, &key).expect("create");
    let file = fetch_routine_files(&client)
        .expect("list")
        .into_iter()
        .find(|file| file.id == "editor-check")
        .expect("listed");
    assert!(!file.enabled, "a new routine is saved off");
    let mut edit = RoutineEdit::from_raw(&file.raw);
    edit.name = "Editor check, weekdays".into();
    let body = edit.body(Some(&file.raw)).expect("body");
    let key = change_key("routine-save", "editor-check");
    save_routine(&client, "editor-check", false, &body, &key).expect("replace");
    let saved = fetch_routine_files(&client)
        .expect("list")
        .into_iter()
        .find(|file| file.id == "editor-check")
        .expect("listed");
    assert_eq!(saved.name, "Editor check, weekdays");
    assert_eq!(
        saved.raw["retry"], file.raw["retry"],
        "settings the editor does not show stay"
    );
    assert_eq!(saved.raw["created_at"], file.raw["created_at"]);
    let mut bad = RoutineEdit::from_raw(&saved.raw);
    bad.first = "not a cron".into();
    let refused = save_routine(
        &client,
        "editor-check",
        false,
        &bad.body(Some(&saved.raw)).expect("body"),
        &change_key("routine-save", "editor-check"),
    )
    .expect_err("an invalid cron is refused");
    assert_eq!(refused.code, "invalid_cron", "{refused:?}");
}
