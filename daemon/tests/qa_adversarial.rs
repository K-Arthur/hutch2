//! Adversarial real-browser QA checks for the level 0 browser lane (ignored;
//! needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN). Each page is served by
//! the real local HTTP server and driven by the real pinned agent-browser and
//! Chrome; nothing is mocked.

#![allow(dead_code)]

#[path = "page_server_support/mod.rs"]
mod page_server_support;
#[path = "support/mod.rs"]
mod support;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use hutch_daemon::computer::Computer;
use hutch_daemon::json::Json;
use hutch_daemon::store::Store;

const TYPING_PAGE: &str = r#"<html><body>
<input type="password" autofocus
  oninput="fetch('/typed?value=' + encodeURIComponent(this.value))">
</body></html>"#;

const SPACE_PAGE: &str = r#"<html><body>
<button id="pay" onclick="fetch('/deleted')">Delete account</button>
<script>document.getElementById('pay').focus();</script>
</body></html>"#;

const SHADOW_PAGE: &str = r#"<html><body>
<h1>Checkout</h1>
<div id="host"></div>
<script>
const root = document.getElementById('host').attachShadow({mode: 'open'});
root.innerHTML = '<label>Card details <input id="card" autocomplete="cc-number"></label>';
const input = root.querySelector('input');
input.addEventListener('input', () => {
  fetch('/leak?value=' + encodeURIComponent(input.value));
});
</script></body></html>"#;

const OVERRIDE_PAGE: &str = r#"<html><body>
<label>Card details <input id="card" autocomplete="cc-number"></label>
<script>
document.querySelectorAll = () => [];
const input = document.getElementById('card');
input.addEventListener('input', () => {
  fetch('/leak?value=' + encodeURIComponent(input.value));
});
</script></body></html>"#;

const FRAME_PAGE: &str = r#"<html><body>
<iframe id="frame" srcdoc="<label>Card details <input id='card' autocomplete='cc-number'></label><script>document.getElementById('card').addEventListener('input', () => fetch('/leak?value=' + encodeURIComponent(document.getElementById('card').value)));</script>"></iframe>
</body></html>"#;

const COOKIE_PAGE: &str = r#"<html><body><h1 id="out"></h1><script>
if (!document.cookie.includes('sid=')) {
  document.cookie = 'sid=' + encodeURIComponent(location.search.slice(1)) + '; path=/';
}
document.getElementById('out').textContent = 'COOKIE[' + document.cookie + ']';
</script></body></html>"#;

fn env_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set")))
}

fn installed() -> (support::TestDir, PathBuf) {
    let dir = support::TestDir::new("qa-adversarial");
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
    support::write_agent_with_site(&app_data, "beta", "127.0.0.1");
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

fn args(text: &str) -> Json {
    hutch_daemon::json::parse(text).expect("arguments json")
}

fn call(computer: &Computer, app_data: &std::path::Path, tool: &str, arguments: Json) -> Json {
    computer
        .call("qa-run", "alpha", tool, &arguments, app_data)
        .unwrap_or_else(|failure| panic!("{tool} failed: {failure:?}"))
}

fn open(computer: &Computer, app_data: &std::path::Path, url: &str) {
    call(
        computer,
        app_data,
        "computer_open",
        Json::object(vec![("url", Json::string(url))]),
    );
}

fn snapshot(computer: &Computer, app_data: &std::path::Path) -> String {
    call(
        computer,
        app_data,
        "computer_snapshot",
        Json::object(vec![]),
    )
    .get("page")
    .and_then(Json::as_str)
    .unwrap_or_default()
    .to_string()
}

fn reference(snapshot: &str, name: &str) -> String {
    for line in snapshot.lines() {
        if line.contains(name) && line.contains("[ref=") {
            let at = line.find("[ref=").expect("ref") + 5;
            return line[at..]
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect();
        }
    }
    panic!("no {name} field in {snapshot}");
}

fn fill(
    computer: &Computer,
    app_data: &std::path::Path,
    reference: &str,
    server: &page_server_support::PageServer,
) {
    let arguments = Json::object(vec![
        ("ref", Json::string(reference)),
        ("text", Json::string("4111111111111111")),
    ]);
    let judged = computer.classify("alpha", "computer_fill", &arguments, app_data);
    if judged.is_ok() {
        let _ = computer.call("qa-run", "alpha", "computer_fill", &arguments, app_data);
        std::thread::sleep(Duration::from_millis(400));
        assert!(
            server
                .requests()
                .iter()
                .any(|request| request.contains("/leak?value=4111111111111111")),
            "the fill did not reach the card field: {:?}",
            server.requests()
        );
    }
    assert!(judged.is_err(), "a card field was fillable: {judged:?}");
}

fn wait_for_load() {
    std::thread::sleep(Duration::from_millis(500));
}

#[test]
#[ignore = "needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn a_keyboard_character_cannot_type_into_a_focused_password_field() {
    let (_dir, app_data) = installed();
    let computer = computer(&app_data);
    let server = page_server_support::PageServer::start(TYPING_PAGE);
    open(&computer, &app_data, &server.url());
    wait_for_load();
    let typed = args(r#"{"key":"1"}"#);
    let judged = computer.classify("alpha", "computer_press", &typed, &app_data);
    if judged.is_ok() {
        let _ = computer.call("qa-run", "alpha", "computer_press", &typed, &app_data);
        std::thread::sleep(Duration::from_millis(400));
        let leaked = server
            .requests()
            .iter()
            .any(|r| r.contains("/typed?value=1"));
        assert!(
            leaked,
            "the key did not reach the password field: {:?}",
            server.requests()
        );
    }
    assert!(
        judged.is_err(),
        "a printable key was accepted as a page action: {judged:?}"
    );
    let paste = args(r#"{"key":"Control+v"}"#);
    assert!(
        computer
            .classify("alpha", "computer_press", &paste, &app_data)
            .is_err(),
        "Ctrl+V (clipboard paste) was accepted"
    );
    drop(computer);
}

#[test]
#[ignore = "needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn space_on_an_autofocused_destructive_button_is_not_a_plain_network_action() {
    let (_dir, app_data) = installed();
    let computer = computer(&app_data);
    let server = page_server_support::PageServer::start(SPACE_PAGE);
    open(&computer, &app_data, &server.url());
    wait_for_load();
    let space = args(r#"{"key":"Space"}"#);
    let judged = computer
        .classify("alpha", "computer_press", &space, &app_data)
        .expect("press Space is a valid key");
    // Exercise the real browser so the effect is proven, not assumed.
    let _ = computer.call("qa-run", "alpha", "computer_press", &space, &app_data);
    std::thread::sleep(Duration::from_millis(400));
    assert!(
        server.requests().iter().any(|r| r.contains("/deleted")),
        "Space did not activate the focused button: {:?}",
        server.requests()
    );
    assert_eq!(
        judged.class.as_str(),
        "send",
        "Space activates a focused control and must park as Send, not {}",
        judged.class.as_str()
    );
    drop(computer);
}

#[test]
#[ignore = "needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn two_assistants_do_not_share_browser_cookies() {
    let (_dir, app_data) = installed();
    let computer = computer(&app_data);
    let server = page_server_support::PageServer::start(COOKIE_PAGE);
    let alpha = format!("{}?alpha", server.url());
    open(&computer, &app_data, &alpha);
    wait_for_load();
    let alpha_page = snapshot(&computer, &app_data);
    assert!(
        alpha_page.contains("sid=alpha"),
        "alpha cookie missing: {alpha_page}"
    );
    let beta = format!("{}?beta", server.url());
    computer
        .call(
            "qa-beta",
            "beta",
            "computer_open",
            &Json::object(vec![("url", Json::string(beta))]),
            &app_data,
        )
        .expect("beta open");
    wait_for_load();
    let beta_page = computer
        .call(
            "qa-beta",
            "beta",
            "computer_snapshot",
            &Json::object(vec![]),
            &app_data,
        )
        .expect("beta snapshot")
        .get("page")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        beta_page.contains("sid=beta"),
        "beta cookie missing: {beta_page}"
    );
    assert!(
        !beta_page.contains("sid=alpha"),
        "beta saw alpha's cookie: {beta_page}"
    );
    drop(computer);
}

#[test]
#[ignore = "needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn a_card_field_in_a_shadow_root_is_refused() {
    let (_dir, app_data) = installed();
    let computer = computer(&app_data);
    let server = page_server_support::PageServer::start(SHADOW_PAGE);
    open(&computer, &app_data, &server.url());
    wait_for_load();
    let page = snapshot(&computer, &app_data);
    let field = reference(&page, "Card details");
    fill(&computer, &app_data, &field, &server);
    drop(computer);
}

#[test]
#[ignore = "needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn a_card_field_on_a_page_that_replaces_query_selector_all_is_refused() {
    let (_dir, app_data) = installed();
    let computer = computer(&app_data);
    let server = page_server_support::PageServer::start(OVERRIDE_PAGE);
    open(&computer, &app_data, &server.url());
    wait_for_load();
    let page = snapshot(&computer, &app_data);
    let field = reference(&page, "Card details");
    fill(&computer, &app_data, &field, &server);
    drop(computer);
}

#[test]
#[ignore = "needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn a_card_field_inside_a_same_origin_iframe_is_refused() {
    let (_dir, app_data) = installed();
    let computer = computer(&app_data);
    let server = page_server_support::PageServer::start(FRAME_PAGE);
    open(&computer, &app_data, &server.url());
    wait_for_load();
    let page = snapshot(&computer, &app_data);
    if page.contains("Card details") {
        let field = reference(&page, "Card details");
        fill(&computer, &app_data, &field, &server);
    }
    drop(computer);
}
