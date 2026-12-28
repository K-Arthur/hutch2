//! Serves a real daemon on the pinned ZeroClaw engine and the scripted stub
//! model for the desktop's end-to-end selftest, then waits for it to finish.
//!
//! Not part of the normal suite. Run it with
//! `HUTCH_ZEROCLAW_BIN=… HUTCH_E2E_HOST_FILE=/tmp/e2e.json cargo test -p
//! hutch-daemon --test desktop_e2e_host -- --ignored`, start
//! `hutch-desktop --selftest abc` with the URL, token, app data and
//! workspace the file names, and write `done` next to the file to stop.
#[path = "provider_support/mod.rs"]
mod provider_support;
#[path = "support/mod.rs"]
mod support;
#[path = "zeroclaw_real_support/mod.rs"]
mod zeroclaw_real_support;

use std::time::{Duration, Instant};

use hutch_daemon::json::Json;
use zeroclaw_real_support::{RealHarness, TOKEN};

#[test]
#[ignore = "a host for the desktop selftest: needs HUTCH_ZEROCLAW_BIN and HUTCH_E2E_HOST_FILE"]
fn serve_a_real_daemon_for_the_desktop_selftest() {
    let file = std::env::var("HUTCH_E2E_HOST_FILE").expect("HUTCH_E2E_HOST_FILE");
    let h = RealHarness::new("desktop-e2e");
    h.create_agent("alpha");
    h.create_agent("beta");
    let workspace = h.dir.path().join("ws-gamma");
    std::fs::create_dir_all(&workspace).expect("gamma workspace");
    let info = Json::object(vec![
        ("url", Json::string(format!("http://127.0.0.1:{}", h.port))),
        ("token", Json::string(TOKEN)),
        ("app_data", Json::string(h.app_data.to_string_lossy())),
        ("workspace", Json::string(workspace.to_string_lossy())),
    ]);
    std::fs::write(&file, info.to_string()).expect("write host file");
    let done = std::path::PathBuf::from(format!("{file}.done"));
    let deadline = Instant::now() + Duration::from_secs(900);
    while !done.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(done.exists(), "the desktop selftest never finished");
}
