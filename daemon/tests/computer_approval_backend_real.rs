//! A real redacted computer approval picture (ignored; needs
//! HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN): the pinned agent-browser and
//! Chrome capture a page with a password field and leave no browser behind.
#[path = "page_server_support/mod.rs"]
mod page_server_support;
#[path = "support/mod.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hutch_daemon::computer::Computer;
use hutch_daemon::json::Json;
use hutch_daemon::store::Store;

const PAGE: &str = r#"<html><head><style>
body{font-family:sans-serif;background:#f6f6f2;margin:0;color:#1c1c1e}
header{background:#fff;border-bottom:1px solid #ddd;padding:14px 24px;display:flex;justify-content:space-between}
main{padding:24px;display:grid;grid-template-columns:1fr 280px;gap:24px}
.card{background:#fff;border:1px solid #ddd;border-radius:12px;padding:20px}
h1{margin:0 0 8px;font-size:24px} h2{margin:0 0 12px;font-size:16px}
.price{font-size:20px;font-weight:700;margin:12px 0}
label{display:block;margin:10px 0 4px;font-size:13px;color:#555}
input{box-sizing:border-box;padding:8px;border:1px solid #bbb;border-radius:6px;width:100%}
button{margin-top:12px;background:#111;color:#fff;border:0;border-radius:8px;padding:10px 16px}
</style></head><body><header><strong>Oak &amp; Co</strong><span>Cart · 2 items</span></header>
<main><section class="card"><h1>Oak desk OD-42</h1><p>Solid oak writing desk, 140 × 70 cm.</p>
<p class="price">$840</p><button type="button">Add to cart</button></section>
<aside class="card"><h2>Your details</h2><label>Name <input id=n value="Sam"></label>
<label>Secret <input type=password id=p value="hunter2"></label><button type="button">Save</button></aside></main></body></html>"#;

fn env_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set")))
}

fn installed() -> (support::TestDir, PathBuf) {
    let dir = support::TestDir::new("cup");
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
    (dir, app_data)
}

fn computer(app_data: &std::path::Path) -> Computer {
    let store = Arc::new(Store::open(app_data.join("transcript.db")).expect("store"));
    Computer::new(app_data.to_path_buf(), store)
}

fn element_ref(snapshot: &str, role: &str, name: &str) -> String {
    let marker = format!("{role} \"{name}\" [ref=");
    let start = snapshot
        .find(&marker)
        .map(|at| at + marker.len())
        .unwrap_or_else(|| panic!("no {role} {name} in {snapshot}"));
    snapshot[start..]
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect()
}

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

fn assert_preview(payload: &Json) {
    let sentence = payload
        .get("sentence")
        .and_then(Json::as_str)
        .expect("sentence");
    assert!(
        sentence.contains("Click") && sentence.contains("Save"),
        "{sentence}"
    );
    let target = payload.get("target").expect("target");
    assert_eq!(target.get("role").and_then(Json::as_str), Some("button"));
    assert_eq!(target.get("name").and_then(Json::as_str), Some("Save"));
    assert!(
        payload
            .get("box")
            .is_some_and(|value| !matches!(value, Json::Null))
    );
    let shot = payload.get("screenshot").expect("screenshot");
    assert_eq!(shot.get("redacted").and_then(Json::as_bool), Some(true));
    assert_eq!(shot.get("width").and_then(Json::as_u64), Some(1280));
    assert!(
        shot.get("height")
            .and_then(Json::as_u64)
            .is_some_and(|height| height > 0),
        "{shot}"
    );
}

fn assert_picture_file(app_data: &std::path::Path, payload: &Json) {
    let id = payload
        .get("screenshot")
        .and_then(|shot| shot.get("artifact_id"))
        .and_then(Json::as_str)
        .expect("artifact id");
    let path = app_data
        .join("computer/screenshots")
        .join(format!("{id}.png"));
    let bytes = std::fs::read(&path).expect("picture saved");
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777,
            0o600
        );
    }
}

#[test]
#[ignore = "needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn an_approval_preview_takes_one_redacted_picture_and_keeps_it_private() {
    let (_dir, app_data) = installed();
    let computer = computer(&app_data);
    let server = page_server_support::PageServer::start(PAGE);
    computer
        .call(
            "run-1",
            "alpha",
            "computer_open",
            &Json::object(vec![("url", Json::string(server.url()))]),
            &app_data,
        )
        .unwrap_or_else(|failure| panic!("open failed: {failure:?}"));
    let snapshot = computer
        .call(
            "run-1",
            "alpha",
            "computer_snapshot",
            &Json::object(vec![]),
            &app_data,
        )
        .expect("snapshot");
    let snapshot = snapshot
        .get("page")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string();
    let save = element_ref(&snapshot, "button", "Save");
    let arguments = Json::object(vec![("ref", Json::string(save))]);
    let judged = computer
        .classify("alpha", "computer_click", &arguments, &app_data)
        .expect("judged click");
    let payload = computer
        .approval_preview("run-1", "alpha", &judged, "save the draft")
        .expect("preview");
    assert_preview(&payload);
    assert_picture_file(&app_data, &payload);
    let private = computer
        .approval_preview("private-1", "alpha", &judged, "private")
        .expect_err("private runs never take a picture");
    assert!(private.contains("private"), "{private}");
    drop(computer);
    assert!(
        gone(&app_data),
        "left running: {:?}",
        browser_processes(&app_data)
    );
}

const OBSERVER_PAGE: &str = r#"<html><body>
<label>Secret <input type=password value="hunter2"></label>
<button type="button">Save</button>
<script>
new MutationObserver((mutations) => {
  for (const mutation of mutations) {
    for (const node of mutation.addedNodes) {
      if (node.nodeType === 1 && node.hasAttribute && node.hasAttribute('data-hutch-preview')) {
        node.remove();
      }
    }
  }
}).observe(document.documentElement, { childList: true, subtree: true });
</script></body></html>"#;

const FRAME_PAGE: &str = r#"<html><body>
<button type="button">Save</button>
<iframe sandbox srcdoc="<input type=password>"></iframe>
</body></html>"#;

const SHADOW_PAGE: &str = r#"<html><body>
<div id="host"></div>
<button type="button">Save</button>
<script>
const root = document.getElementById('host').attachShadow({ mode: 'open' });
root.innerHTML = '<label>Secret <input type=password value="hunter2"></label>';
</script></body></html>"#;

fn preview_of(html: &'static str) -> (support::TestDir, PathBuf, Json) {
    let (dir, app_data) = installed();
    let computer = computer(&app_data);
    let server = page_server_support::PageServer::start(html);
    computer
        .call(
            "run-1",
            "alpha",
            "computer_open",
            &Json::object(vec![("url", Json::string(server.url()))]),
            &app_data,
        )
        .unwrap_or_else(|failure| panic!("open failed: {failure:?}"));
    let snapshot = computer
        .call(
            "run-1",
            "alpha",
            "computer_snapshot",
            &Json::object(vec![]),
            &app_data,
        )
        .expect("snapshot");
    let snapshot = snapshot
        .get("page")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string();
    let save = element_ref(&snapshot, "button", "Save");
    let arguments = Json::object(vec![("ref", Json::string(save))]);
    let judged = computer
        .classify("alpha", "computer_click", &arguments, &app_data)
        .expect("judged click");
    let payload = computer
        .approval_preview("run-1", "alpha", &judged, "save the draft")
        .expect("preview");
    drop(computer);
    (dir, app_data, payload)
}

fn no_picture_files(app_data: &Path) -> bool {
    let root = app_data.join("computer/screenshots");
    std::fs::read_dir(root)
        .map(|entries| {
            entries
                .flatten()
                .all(|entry| entry.path().extension().and_then(|ext| ext.to_str()) != Some("png"))
        })
        .unwrap_or(true)
}

#[test]
#[ignore = "needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn a_page_that_removes_the_overlay_gets_no_picture() {
    let (_dir, app_data, payload) = preview_of(OBSERVER_PAGE);
    assert!(
        matches!(payload.get("screenshot"), Some(Json::Null)),
        "an unredacted picture was kept: {payload}"
    );
    assert!(no_picture_files(&app_data), "a PNG was left in the store");
}

#[test]
#[ignore = "needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn a_page_with_an_uninspected_frame_gets_no_picture() {
    let (_dir, app_data, payload) = preview_of(FRAME_PAGE);
    assert!(
        matches!(payload.get("screenshot"), Some(Json::Null)),
        "a picture was kept without inspecting the frame: {payload}"
    );
    assert!(no_picture_files(&app_data), "a PNG was left in the store");
}

#[test]
#[ignore = "needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn a_secret_field_in_a_shadow_root_still_gets_a_picture() {
    let (_dir, _app_data, payload) = preview_of(SHADOW_PAGE);
    assert!(
        !matches!(payload.get("screenshot"), None | Some(Json::Null)),
        "the shadow-root page picture was refused: {payload}"
    );
    assert_picture_file(&_app_data, &payload);
}
