//! The browser backend on its own, without the engine (run with --ignored):
//! the real agent-browser and Chrome through `computer::Computer`. Needs
//! HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN.
#[path = "page_server_support/mod.rs"]
mod page_server_support;
#[path = "support/mod.rs"]
mod support;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hutch_daemon::computer::Computer;
use hutch_daemon::json::Json;
use hutch_daemon::store::Store;

fn env_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set")))
}

const PAGE: &str = r#"<html><body><label>Name <input id=n></label><label>Secret <input type=password id=p></label><button>Save</button></body></html>"#;

fn installed() -> (support::TestDir, PathBuf) {
    let dir = support::TestDir::new("computer-backend");
    let app_data = dir.app_data();
    hutch_daemon::computer::backend::install(
        &app_data,
        &env_path("HUTCH_AGENT_BROWSER_BIN"),
        &env_path("HUTCH_CHROME_BIN"),
    )
    .expect("install");
    (dir, app_data)
}

fn computer(app_data: &std::path::Path) -> Computer {
    let store = Arc::new(Store::open(app_data.join("transcript.db")).expect("store"));
    Computer::new(app_data.to_path_buf(), store)
}

fn open(computer: &Computer, url: &str) {
    computer
        .call(
            "run-1",
            "alpha",
            "computer_open",
            &Json::object(vec![("url", Json::string(url))]),
        )
        .unwrap_or_else(|failure| panic!("open failed: {failure:?}"));
}

/// Processes still running with this assistant's profile folder.
fn browser_processes(app_data: &std::path::Path) -> Vec<String> {
    let profile = app_data.join("computer/profiles/alpha");
    let out = std::process::Command::new("pgrep")
        .args(["-a", "-f", &profile.display().to_string()])
        .output()
        .expect("pgrep");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

fn gone(app_data: &std::path::Path) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if browser_processes(app_data).is_empty() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

fn reference(snapshot: &str, name: &str) -> String {
    let marker = format!("textbox \\\"{name}\\\" [ref=");
    let plain = format!("textbox \"{name}\" [ref=");
    let start = snapshot
        .find(&marker)
        .map(|at| at + marker.len())
        .or_else(|| snapshot.find(&plain).map(|at| at + plain.len()))
        .unwrap_or_else(|| panic!("no {name} field in {snapshot}"));
    snapshot[start..]
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect()
}

#[test]
#[ignore = "needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn a_session_reads_the_page_refuses_its_password_field_and_leaves_nothing_running() {
    let (_dir, app_data) = installed();
    let computer = computer(&app_data);
    let server = page_server_support::PageServer::start(PAGE);
    open(&computer, &server.url());
    let snapshot = computer
        .call("run-1", "alpha", "computer_snapshot", &Json::object(vec![]))
        .expect("snapshot")
        .to_string();
    assert!(snapshot.contains("untrusted-page"), "{snapshot}");
    let fill = |name: &str| {
        let arguments = Json::object(vec![
            ("ref", Json::string(reference(&snapshot, name))),
            ("text", Json::string("x")),
        ]);
        computer.classify("alpha", "computer_fill", &arguments)
    };
    let secret = fill("Secret");
    assert!(
        secret.is_err(),
        "the password field was fillable: {secret:?}"
    );
    let name = fill("Name").expect("the name field is fillable");
    assert_eq!(name.target, server.url());
    assert!(!browser_processes(&app_data).is_empty());
    drop(computer);
    assert!(
        gone(&app_data),
        "left running: {:?}",
        browser_processes(&app_data)
    );
}

#[test]
#[ignore = "needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn a_browser_left_by_a_stopped_daemon_is_stopped_when_the_next_one_starts() {
    let (_dir, app_data) = installed();
    let server = page_server_support::PageServer::start(PAGE);
    let first = computer(&app_data);
    open(&first, &server.url());
    // The first daemon dies without closing anything.
    std::mem::forget(first);
    let left: Vec<String> = browser_processes(&app_data)
        .into_iter()
        .filter(|line| line.contains("--user-data-dir"))
        .collect();
    assert!(!left.is_empty(), "no Chrome was running");
    let second = computer(&app_data);
    open(&second, &server.url());
    let chrome_pids: Vec<&str> = left
        .iter()
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    let still: Vec<String> = browser_processes(&app_data)
        .into_iter()
        .filter(|line| {
            chrome_pids
                .iter()
                .any(|pid| line.starts_with(&format!("{pid} ")))
        })
        .collect();
    assert!(still.is_empty(), "the old Chrome survived: {still:?}");
    drop(second);
}
