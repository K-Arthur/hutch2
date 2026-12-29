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
    let workspace = app_data.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let policy = format!(
        r#"{{"policy_version":"1.1.0","workspace":"{}","park_ttl_seconds":60,"barred_classes":["sign"],"allowlists":{{"paths":[],"commands":[],"domains":[{{"id":"local","value":"127.0.0.1","private":true,"include_subdomains":false,"auto_allow":true}}]}},"caps":{{}},"profile_by_bot":{{}}}}"#,
        workspace.display()
    );
    std::fs::create_dir_all(app_data.join("policy")).expect("policy dir");
    std::fs::write(app_data.join("policy/policy.json"), policy).expect("policy");
    hutch_daemon::computer::backend::install(
        &app_data,
        &env_path("HUTCH_AGENT_BROWSER_BIN"),
        &env_path("HUTCH_CHROME_BIN"),
    )
    .expect("install");
    for id in ["alpha", "beta"] {
        support::write_agent_with_site(&app_data, id, "127.0.0.1");
    }
    (dir, app_data)
}

fn computer(app_data: &std::path::Path) -> Computer {
    let store = Arc::new(Store::open(app_data.join("transcript.db")).expect("store"));
    Computer::new(app_data.to_path_buf(), store)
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

fn two_assistants_keep_separate_browsers(
    computer: &Computer,
    app_data: &std::path::Path,
    url: &str,
) {
    let opened = computer
        .call(
            "run-beta",
            "beta",
            "computer_open",
            &Json::object(vec![("url", Json::string(url))]),
            app_data,
        )
        .unwrap_or_else(|failure| panic!("beta open failed: {failure:?}"));
    assert_eq!(opened.get("done").and_then(Json::as_str), Some("opened"));
    let snapshot = computer
        .call(
            "run-beta",
            "beta",
            "computer_snapshot",
            &Json::object(vec![]),
            app_data,
        )
        .expect("beta snapshot")
        .to_string();
    assert!(snapshot.contains("untrusted-page"), "{snapshot}");
    let both = computer.sessions().to_string();
    assert!(both.contains("\"bot_id\":\"alpha\""), "{both}");
    assert!(both.contains("\"bot_id\":\"beta\""), "{both}");
    assert!(computer.stop("alpha"), "alpha did not stop");
    let after_alpha = computer.sessions().to_string();
    assert!(
        !after_alpha.contains("\"bot_id\":\"alpha\""),
        "{after_alpha}"
    );
    assert!(after_alpha.contains("\"bot_id\":\"beta\""), "{after_alpha}");
    assert!(computer.stop("beta"), "beta did not stop");
    assert_eq!(computer.sessions(), Json::Array(Vec::new()));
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
    open(&computer, &app_data, &server.url());
    let snapshot = computer
        .call(
            "run-1",
            "alpha",
            "computer_snapshot",
            &Json::object(vec![]),
            &app_data,
        )
        .expect("snapshot")
        .to_string();
    assert!(snapshot.contains("untrusted-page"), "{snapshot}");
    let fill = |name: &str| {
        let arguments = Json::object(vec![
            ("ref", Json::string(reference(&snapshot, name))),
            ("text", Json::string("x")),
        ]);
        computer.classify("alpha", "computer_fill", &arguments, &app_data)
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

const MORE_PAGE: &str = r#"<html><body><h1>Form</h1>
<label>Name <input id=n></label>
<label for=c>Color</label><select id=c aria-label="Color"><option value=red>Red</option><option value=blue>Blue</option></select>
<input type=file aria-label="Upload field">
<a href="/help.txt" download="help.txt">Download help</a>
<button>Save</button><div style="height:2000px">Tall</div><p>Saved</p>
<script>
fetch('/self-ok').catch(() => {});
fetch('http://localhost:' + location.port + '/blocked').catch(() => {});
</script></body></html>"#;

fn call_ok(computer: &Computer, app_data: &std::path::Path, tool: &str, arguments: Json) -> Json {
    computer
        .call("run-2", "alpha", tool, &arguments, app_data)
        .unwrap_or_else(|failure| panic!("{tool} failed: {failure:?}"))
}

fn snapshot_page(computer: &Computer, app_data: &std::path::Path) -> String {
    let value = call_ok(
        computer,
        app_data,
        "computer_snapshot",
        Json::object(vec![]),
    );
    value
        .get("page")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string()
}

fn ref_named(snapshot: &str, name: &str) -> String {
    let line = snapshot
        .lines()
        .find(|line| line.contains(name) && line.contains("ref="))
        .unwrap_or_else(|| panic!("no {name} in {snapshot}"));
    let start = line.find("ref=").expect("ref") + 4;
    line[start..]
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect()
}

fn args(text: &str) -> Json {
    hutch_daemon::json::parse(text).expect("arguments json")
}

fn scroll_select_wait_tabs(computer: &Computer, app_data: &std::path::Path, base: &str) {
    call_ok(
        computer,
        app_data,
        "computer_scroll",
        args(r#"{"direction":"down","amount":400}"#),
    );
    let snapshot = snapshot_page(computer, app_data);
    let color = ref_named(&snapshot, "Color");
    let chose = call_ok(
        computer,
        app_data,
        "computer_select",
        Json::object(vec![
            ("ref", Json::string(&color)),
            ("values", Json::Array(vec![Json::string("Blue")])),
            ("by", Json::string("label")),
        ]),
    );
    assert_eq!(
        chose.get("done").and_then(Json::as_str),
        Some("chose"),
        "{chose}"
    );
    call_ok(
        computer,
        app_data,
        "computer_wait",
        args(r#"{"for":"text","text":"Saved"}"#),
    );
    let listed = call_ok(
        computer,
        app_data,
        "computer_tabs",
        args(r#"{"action":"list"}"#),
    );
    assert!(listed.to_string().contains("untrusted-page"), "{listed}");
    let opened = Json::object(vec![
        ("action", Json::string("new")),
        ("url", Json::string(format!("{base}second"))),
    ]);
    call_ok(computer, app_data, "computer_tabs", opened);
    call_ok(
        computer,
        app_data,
        "computer_tabs",
        args(r#"{"action":"close"}"#),
    );
}

fn upload_and_download(computer: &Computer, app_data: &std::path::Path, upload: &std::path::Path) {
    let snapshot = snapshot_page(computer, app_data);
    let field = ref_named(&snapshot, "Upload field");
    let uploaded = call_ok(
        computer,
        app_data,
        "computer_upload",
        Json::object(vec![
            ("ref", Json::string(&field)),
            (
                "files",
                Json::Array(vec![Json::string(upload.to_string_lossy())]),
            ),
        ]),
    );
    assert!(uploaded.to_string().contains("report.txt"), "{uploaded}");
    let snapshot = snapshot_page(computer, app_data);
    let link = ref_named(&snapshot, "Download help");
    let downloaded = call_ok(
        computer,
        app_data,
        "computer_download",
        Json::object(vec![
            ("ref", Json::string(&link)),
            ("name", Json::string("help.txt")),
        ]),
    );
    assert_eq!(
        downloaded.get("name").and_then(Json::as_str),
        Some("help.txt"),
        "{downloaded}"
    );
    let saved = app_data.join("computer/downloads/alpha/help.txt");
    assert!(saved.is_file(), "download missing at {}", saved.display());
    assert!(
        std::fs::read_to_string(&saved)
            .expect("download")
            .contains("<html>"),
        "unexpected download"
    );
}

#[test]
#[ignore = "needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn history_scroll_select_wait_tabs_upload_and_download_work_on_a_real_page() {
    let (_dir, app_data) = installed();
    let workspace = app_data.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let upload = workspace.join("report.txt");
    std::fs::write(&upload, b"hello from the workspace").expect("upload file");
    let computer = computer(&app_data);
    let server = page_server_support::PageServer::start(MORE_PAGE);
    open(&computer, &app_data, &server.url());
    call_ok(
        &computer,
        &app_data,
        "computer_wait",
        args(r#"{"for":"ms","ms":500}"#),
    );
    scroll_select_wait_tabs(&computer, &app_data, &server.url());
    upload_and_download(&computer, &app_data, &upload);
    two_assistants_keep_separate_browsers(&computer, &app_data, &server.url());
    let requests = server.requests();
    assert!(
        requests.iter().any(|line| line.contains("/self-ok")),
        "the page's script did not run: {requests:?}"
    );
    assert!(
        !requests.iter().any(|line| line.contains("/blocked")),
        "a page reached localhost outside the allowlist: {requests:?}"
    );
    drop(computer);
}

#[test]
#[ignore = "needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn a_browser_left_by_a_stopped_daemon_is_stopped_when_the_next_one_starts() {
    let (_dir, app_data) = installed();
    let server = page_server_support::PageServer::start(PAGE);
    let first = computer(&app_data);
    open(&first, &app_data, &server.url());
    // The first daemon dies without closing anything.
    std::mem::forget(first);
    let left: Vec<String> = browser_processes(&app_data)
        .into_iter()
        .filter(|line| line.contains("--user-data-dir"))
        .collect();
    assert!(!left.is_empty(), "no Chrome was running");
    let second = computer(&app_data);
    open(&second, &app_data, &server.url());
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
