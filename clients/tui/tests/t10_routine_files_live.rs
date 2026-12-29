//! The Routines screen's calls against a running daemon (run with --ignored).
//! Start `hutch-daemon serve` with the pinned ZeroClaw, create an agent and a
//! routine with id `weekly-report`, then set HUTCH_TUI_LIVE_PORT and
//! HUTCH_TUI_LIVE_TOKEN. The token comes from the environment only.

use hutch_tui::api_routines::{
    fetch_routine_files, fetch_routine_history, run_routine_now, set_routine_enabled,
};
use hutch_tui::api_work::change_key;
use hutch_tui::channel::DaemonClient;
use hutch_tui::work::routines::history_lines;

fn client() -> DaemonClient {
    let port = std::env::var("HUTCH_TUI_LIVE_PORT")
        .expect("HUTCH_TUI_LIVE_PORT")
        .parse()
        .expect("port");
    let token = std::env::var("HUTCH_TUI_LIVE_TOKEN").expect("HUTCH_TUI_LIVE_TOKEN");
    DaemonClient::new("127.0.0.1", port, token)
}

fn enabled(client: &DaemonClient) -> bool {
    fetch_routine_files(client)
        .expect("list")
        .into_iter()
        .find(|file| file.id == "weekly-report")
        .expect("weekly-report")
        .enabled
}

#[test]
#[ignore = "needs a running daemon: see the file comment"]
fn the_terminal_turns_a_routine_off_and_on_and_runs_it_once() {
    let client = client();
    let files = fetch_routine_files(&client).expect("list");
    assert!(
        files
            .iter()
            .any(|file| file.id == "weekly-report" && file.source == "routine")
    );
    let key = change_key("routine-enabled", "weekly-report");
    set_routine_enabled(&client, "weekly-report", false, &key).expect("off");
    assert!(!enabled(&client));
    let replay = set_routine_enabled(&client, "weekly-report", false, &key).expect("replay");
    assert!(
        !enabled(&client),
        "a replayed key changes nothing: {replay}"
    );
    set_routine_enabled(
        &client,
        "weekly-report",
        true,
        &change_key("routine-enabled", "weekly-report"),
    )
    .expect("on");
    assert!(enabled(&client));
    let run_key = change_key("routine-run", "weekly-report");
    let started = run_routine_now(&client, "weekly-report", &run_key).expect("run");
    let again = run_routine_now(&client, "weekly-report", &run_key).expect("replay");
    assert_eq!(again["replayed"], true, "{started} then {again}");
    let refused = set_routine_enabled(&client, "assistant:alpha", false, "k").expect_err("id");
    assert_eq!(refused.code, "invalid_routine_id");
    let last = fetch_routine_files(&client)
        .expect("list")
        .into_iter()
        .find(|file| file.id == "weekly-report")
        .and_then(|file| file.last_firing)
        .expect("a firing");
    assert_eq!(last["manual"], true, "{last}");
    let history = fetch_routine_history(&client, "weekly-report").expect("history");
    let lines = history_lines(&history);
    assert!(lines[0].contains(" · run now · "), "{lines:?}");
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("    attempt 1 · ")),
        "{lines:?}"
    );
}
