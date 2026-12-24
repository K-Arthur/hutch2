mod support;

use hutch_tui::app::App;
use hutch_tui::events::WorkerCommand;
use hutch_tui::model::DaemonStatus;
use support::t3::*;
use support::t5::*;

const START: usize = 0;
const STOP: usize = 1;
const RESTART: usize = 2;
const REFRESH: usize = 3;

fn status(state: &str) -> DaemonStatus {
    DaemonStatus {
        state: state.into(),
        word: format!("engine {state}"),
        detail: String::new(),
        intended: "running".into(),
        pid: None,
        failure: None,
        log_path: "/tmp/hutch/engine.log".into(),
        restart_count: 0,
    }
}

fn enabled(app: &App) -> [bool; 4] {
    [START, STOP, RESTART, REFRESH].map(|index| app.engine_action_enabled(index))
}

/// Which of start, stop, restart, refresh the overlay offers in each state.
/// The daemon refuses a start while the supervisor believes the engine is
/// ready, starting or restarting, even when its process is gone (409), and
/// `stop` clears every one of those states, so a state the person can get stuck
/// in must always offer Stop and Restart.
#[test]
fn every_engine_state_offers_a_way_out() {
    let cases: [(&str, [bool; 4]); 6] = [
        ("stopped", [true, false, false, true]),
        ("running", [false, true, true, true]),
        ("starting", [false, true, true, true]),
        ("unreachable", [false, true, true, true]),
        ("crashed", [true, true, true, true]),
        ("stopping", [false, false, false, true]),
    ];
    let (mut app, _rx) = wired(t5_app("engine-states"));
    for (state, expected) in cases {
        app.status = Some(status(state));
        assert_eq!(enabled(&app), expected, "state {state}");
    }
    app.status = None;
    assert_eq!(enabled(&app), [true, false, false, true], "no status yet");
}

#[test]
fn restart_works_from_an_unreachable_engine() {
    let (mut app, rx) = wired(t5_app("engine-unreachable"));
    app.status = Some(status("unreachable"));
    let _ = drain(&rx);
    app.activate_engine_action(RESTART);
    assert!(
        drain(&rx)
            .iter()
            .any(|command| matches!(command, WorkerCommand::RestartDaemon)),
        "Restart must reach the daemon"
    );
}
