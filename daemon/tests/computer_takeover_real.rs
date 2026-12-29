//! Take over and hand back on the real agent-browser and Chrome (run with
//! --ignored). Needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN.
#[path = "page_server_support/mod.rs"]
mod page_server_support;
#[path = "support/mod.rs"]
mod support;

use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use hutch_daemon::computer::Computer;
use hutch_daemon::json::Json;
use hutch_daemon::store::Store;

const PAGE: &str = r#"<html><head><title>Takeover</title></head><body style="margin:0">
<input id=n aria-label="Name" style="position:absolute;left:10px;top:10px;width:300px;height:40px">
<button id=b style="position:absolute;left:10px;top:60px;width:120px;height:40px" onclick="this.textContent='Applied: '+document.getElementById('n').value">Apply</button></body></html>"#;

fn env_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set")))
}

fn installed() -> (support::TestDir, PathBuf, Arc<Store>, Computer) {
    let dir = support::TestDir::new("computer-takeover");
    let app_data = dir.app_data();
    let workspace = app_data.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let policy = format!(
        r#"{{"policy_version":"1.1.0","workspace":"{}","park_ttl_seconds":60,"barred_classes":["sign"],"allowlists":{{"paths":[],"commands":[],"domains":[{{"id":"local","value":"127.0.0.1","private":true,"include_subdomains":false,"auto_allow":true}}]}},"caps":{{}},"profile_by_bot":{{}}}}"#,
        workspace.display()
    );
    std::fs::create_dir_all(app_data.join("policy")).expect("policy dir");
    std::fs::write(app_data.join("policy/policy.json"), policy).expect("policy");
    support::write_agent_with_site(&app_data, "alpha", "127.0.0.1");
    hutch_daemon::computer::backend::install(
        &app_data,
        &env_path("HUTCH_AGENT_BROWSER_BIN"),
        &env_path("HUTCH_CHROME_BIN"),
    )
    .expect("install");
    let store = Arc::new(Store::open(app_data.join("transcript.db")).expect("store"));
    store
        .start_run(hutch_daemon::store::RunStart {
            run_id: "run-1".to_string(),
            session_id: Some("session-1".to_string()),
            prompt: "take over".to_string(),
            bot_id: "alpha".to_string(),
            backend: "zeroclaw".to_string(),
            provider: "stub".to_string(),
            model: "p0-stub".to_string(),
            routing_chain: Vec::new(),
            routing_index: 0,
            turn: 1,
            occurred_at: "2026-12-29T00:00:00Z".to_string(),
        })
        .expect("start run");
    let computer = Computer::new(app_data.clone(), Arc::clone(&store));
    (dir, app_data, store, computer)
}

fn open(computer: &Computer, app_data: &std::path::Path, url: &str) {
    computer
        .call(
            "run-1",
            "alpha",
            "computer_open",
            &Json::object(vec![("url", Json::string(url))]),
            app_data,
        )
        .unwrap_or_else(|failure| panic!("open failed: {failure:?}"));
}

fn snapshot_result(
    computer: &Computer,
    app_data: &std::path::Path,
) -> Result<String, (u16, String, String)> {
    computer
        .call(
            "run-1",
            "alpha",
            "computer_snapshot",
            &Json::object(vec![]),
            app_data,
        )
        .map(|value| {
            value
                .get("page")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_string()
        })
}

fn snapshot(computer: &Computer, app_data: &std::path::Path) -> String {
    snapshot_result(computer, app_data).unwrap_or_else(|failure| panic!("snapshot: {failure:?}"))
}

fn state_of(sessions: &Json) -> String {
    sessions
        .as_array()
        .and_then(|items| items.first())
        .and_then(|item| item.get("state"))
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

fn mouse(event: &str, x: i64, y: i64) -> Json {
    Json::object(vec![
        ("type", Json::string("input_mouse")),
        ("eventType", Json::string(event)),
        ("x", Json::from(x)),
        ("y", Json::from(y)),
        ("button", Json::string("left")),
        ("clickCount", Json::from(1)),
    ])
}

fn typed(text: &str) -> Json {
    Json::object(vec![
        ("type", Json::string("input_insert_text")),
        ("text", Json::string(text)),
    ])
}

fn click(computer: &Computer, x: i64, y: i64) {
    for event in ["mouseMoved", "mousePressed", "mouseReleased"] {
        computer
            .send_input("alpha", mouse(event, x, y))
            .unwrap_or_else(|failure| panic!("{event}: {failure:?}"));
    }
}

fn first_frame(receiver: &mpsc::Receiver<Json>) -> Json {
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    while std::time::Instant::now() < deadline {
        let value = receiver
            .recv_timeout(Duration::from_millis(500))
            .unwrap_or(Json::Null);
        if value.get("type").and_then(Json::as_str) == Some("frame") {
            return value;
        }
    }
    panic!("no live frame arrived");
}

fn states_in(store: &Store) -> Vec<String> {
    let detail = store.run("run-1").expect("store").expect("run detail");
    detail
        .unmapped
        .iter()
        .filter(|record| {
            record.get("reason").and_then(Json::as_str) == Some("computer.session.state")
        })
        .filter_map(|record| {
            record
                .get("raw")
                .and_then(|raw| raw.get("state"))
                .and_then(Json::as_str)
                .map(str::to_string)
        })
        .collect()
}

fn live_view(computer: &Computer) -> hutch_daemon::computer::LiveSubscription {
    let (sender, receiver) = mpsc::sync_channel(8);
    let (initial, live) = computer.subscribe_live("alpha", sender).expect("live");
    assert_eq!(
        initial.get("state").and_then(Json::as_str),
        Some("take_over"),
        "{initial}"
    );
    let frame = first_frame(&receiver);
    assert!(
        frame
            .get("data")
            .and_then(Json::as_str)
            .is_some_and(|data| data.len() > 100),
        "empty frame: {frame}"
    );
    live
}

fn assert_recorded_states(store: &Store) {
    let states = states_in(store);
    assert!(
        states.iter().any(|state| state == "take_over")
            && states.iter().any(|state| state == "agent_controlled"),
        "{states:?}"
    );
}

#[test]
#[ignore = "needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn takeover_waits_for_handback_and_the_agent_sees_the_changed_page() {
    let (_dir, app_data, store, computer) = installed();
    let server = page_server_support::PageServer::start(PAGE);
    open(&computer, &app_data, &server.url());
    let before = snapshot(&computer, &app_data);
    assert!(before.contains("Apply"), "{before}");
    assert!(
        computer.send_input("alpha", typed("x")).is_err(),
        "input is refused while the agent controls the browser"
    );
    let taken = computer.takeover("alpha").expect("takeover");
    assert_eq!(
        taken.get("state").and_then(Json::as_str),
        Some("take_over"),
        "{taken}"
    );
    assert_eq!(state_of(&computer.sessions()), "take_over");

    let live = live_view(&computer);
    let computer = Arc::new(computer);
    let app = app_data.clone();
    let waiting = {
        let computer = Arc::clone(&computer);
        std::thread::spawn(move || snapshot(&computer, &app))
    };
    std::thread::sleep(Duration::from_millis(350));
    assert!(
        !waiting.is_finished(),
        "the call did not wait for hand back"
    );
    click(&computer, 50, 30);
    computer
        .send_input("alpha", typed("changed"))
        .expect("type");
    click(&computer, 50, 80);
    let back = computer.handback("alpha").expect("handback");
    assert_eq!(
        back.get("state").and_then(Json::as_str),
        Some("agent_controlled"),
        "{back}"
    );
    drop(live);
    let after = waiting.join().expect("waiting snapshot panicked");
    assert!(after.contains("Applied: changed"), "{after}");
    assert!(after.contains("untrusted-page"), "{after}");
    assert_eq!(state_of(&computer.sessions()), "agent_controlled");
    assert_recorded_states(&store);
}

#[test]
#[ignore = "needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn pause_waits_without_changing_the_page_and_stop_wakes_a_waiting_call() {
    let (_dir, app_data, _store, computer) = installed();
    let server = page_server_support::PageServer::start(PAGE);
    open(&computer, &app_data, &server.url());
    let before = snapshot(&computer, &app_data);
    assert!(before.contains("Apply"), "{before}");
    let paused = computer.pause("alpha").expect("pause");
    assert_eq!(
        paused.get("state").and_then(Json::as_str),
        Some("paused"),
        "{paused}"
    );
    let computer = Arc::new(computer);
    let app = app_data.clone();
    let waiting = {
        let computer = Arc::clone(&computer);
        std::thread::spawn(move || snapshot(&computer, &app))
    };
    std::thread::sleep(Duration::from_millis(250));
    assert!(!waiting.is_finished(), "the call did not wait while paused");
    computer.resume("alpha").expect("resume");
    let page = waiting.join().expect("waiting call panicked");
    assert!(page.contains("Apply"), "{page}");

    computer.pause("alpha").expect("pause again");
    let app = app_data.clone();
    let waiting = {
        let computer = Arc::clone(&computer);
        std::thread::spawn(move || snapshot_result(&computer, &app))
    };
    std::thread::sleep(Duration::from_millis(200));
    assert!(computer.stop("alpha"), "stop said no browser was open");
    let outcome = waiting.join().expect("blocked call panicked");
    assert!(
        outcome.is_err(),
        "a stopped browser call succeeded: {outcome:?}"
    );
}
