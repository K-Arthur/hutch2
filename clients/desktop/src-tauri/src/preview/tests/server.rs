use std::fs;
use std::path::Path;

use super::{Fixture, open_port, port_of, request};

use crate::preview::PreviewManager;
use crate::preview::manager::Opened;

fn preview_fixture(name: &str) -> (Fixture, PreviewManager, Opened, u16, String) {
    let fixture = Fixture::new(name);
    let html = fixture.write(
        "index.html",
        "<!doctype html><html><head><link rel=\"stylesheet\" href=\"./style.css\"></head><body><h1>Hello</h1><script src=\"./app.js\"></script></body></html>",
    );
    fixture.write("style.css", "body { color: #111; }");
    fixture.write("app.js", "document.title = 'local';");
    fixture.write("data.json", "{\"ok\":true}");
    fixture.write(
        "image.svg",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>",
    );
    fixture.attach("index", "index.html", &html);
    let manager = PreviewManager::new();
    let opened = fixture.open(&manager, "index");
    let port = port_of(&opened);
    let (_, target) = open_port(port, &opened);
    (fixture, manager, opened, port, target)
}

fn assert_asset_mimes(port: u16, prefix: &str) {
    let css = request(port, "GET", &format!("{prefix}style.css"));
    assert_eq!(css.status, 200);
    assert_eq!(css.header("content-type"), "text/css; charset=utf-8");
    assert_eq!(css.text(), "body { color: #111; }");
    let js = request(port, "GET", &format!("{prefix}app.js"));
    assert_eq!(js.header("content-type"), "text/javascript; charset=utf-8");
    let json = request(port, "GET", &format!("{prefix}data.json"));
    assert_eq!(
        json.header("content-type"),
        "application/json; charset=utf-8"
    );
    let svg = request(port, "GET", &format!("{prefix}image.svg"));
    assert_eq!(svg.header("content-type"), "image/svg+xml");
    let unknown = request(port, "GET", &format!("{prefix}missing.bin"));
    assert_eq!(unknown.status, 404);
    assert_eq!(unknown.header("content-type"), "text/plain; charset=utf-8");
}

#[test]
fn serves_html_assets_headers_csp_and_bridge_with_head_and_methods() {
    let (_fixture, _manager, opened, port, target) = preview_fixture("serve");
    let response = request(port, "GET", &target);
    assert_eq!(response.status, 200);
    assert_eq!(response.header("content-type"), "text/html; charset=utf-8");
    assert_eq!(response.header("cache-control"), "no-store");
    assert_eq!(response.header("x-content-type-options"), "nosniff");
    assert_eq!(response.header("referrer-policy"), "no-referrer");
    assert_eq!(
        response.header("cross-origin-resource-policy"),
        "same-origin"
    );
    assert_eq!(response.header("cross-origin-opener-policy"), "same-origin");
    assert!(response.header("permissions-policy").contains("camera=()"));
    assert!(
        response
            .header("permissions-policy")
            .contains("microphone=()")
    );
    let csp = response.header("content-security-policy");
    assert!(csp.contains("default-src 'self' data: blob:"));
    assert!(csp.contains("connect-src 'self'"));
    assert!(csp.contains("form-action 'none'"));
    assert!(csp.contains("navigate-to 'self'"));
    let body = response.text();
    assert!(body.contains("data-hutch-preview"));
    assert!(body.contains("__hutchPreview"));
    assert!(body.contains("<h1>Hello</h1>"));
    assert!(!body.contains("__TAURI__"));

    let prefix = format!("/p/{}/", opened.preview_id);
    assert_asset_mimes(port, &prefix);
    let head = request(port, "HEAD", &target);
    assert_eq!(head.status, 200);
    assert!(head.body.is_empty());
    assert_eq!(
        head.header("content-length").parse::<usize>().unwrap(),
        response.body.len()
    );
    let query = request(port, "GET", &format!("{target}?__hutch_reload=4"));
    assert_eq!(query.status, 200);
    assert_eq!(query.body, response.body);
    let post = request(port, "POST", &target);
    assert_eq!(post.status, 405);
    assert_eq!(post.header("allow"), "GET, HEAD");
    assert_eq!(post.header("cache-control"), "no-store");
}

#[test]
fn traversal_symlink_dotfile_and_bad_tokens_never_leak_outside_files() {
    let (fixture, manager, opened, port, _target) = preview_fixture("secure");
    let outside = fixture.root.join("outside.html");
    fs::write(&outside, "SECRET_OUTSIDE_BYTES").expect("outside");
    fs::write(fixture.workspace.join(".env"), "SECRET_ENV").expect("dotfile");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, fixture.workspace.join("escape.html"))
        .expect("escape symlink");
    let token = &opened.preview_id;
    let paths = [
        "../outside.html",
        "%2e%2e/outside.html",
        "..%2foutside.html",
        "..%5coutside.html",
        "%2e%2e%2foutside.html",
        "%252e%252e%252foutside.html",
        "%2fetc%2fpasswd",
        "C:%5coutside.html",
        "a%00b",
        ".env",
        ".git/config",
        "escape.html",
    ];
    for path in paths {
        let response = request(port, "GET", &format!("/p/{token}/{path}"));
        assert!(
            response.status == 403 || response.status == 404,
            "{path} returned {}",
            response.status
        );
        assert!(!response.text().contains("SECRET"), "{path} leaked content");
        assert!(!response.head.contains(token), "{path} echoed token");
    }
    let unknown = "0".repeat(32);
    let missing = request(port, "GET", &format!("/p/{unknown}/index.html"));
    assert_eq!(missing.status, 404);
    assert!(!missing.head.contains(&unknown));
    assert_eq!(request(port, "GET", "/p/").status, 404);
    assert_eq!(request(port, "GET", "/index.html").status, 404);
    assert!(manager.close(token));
    assert_eq!(
        request(port, "GET", &format!("/p/{token}/index.html")).status,
        404
    );
}

#[test]
fn directories_serve_index_only_and_oversized_assets_return_413() {
    let fixture = Fixture::new("dirs");
    let html = fixture.write("index.html", "<h1>root</h1>");
    fixture.attach("index", "index.html", &html);
    fixture.write("sub/index.html", "<h1>sub</h1>");
    fixture.write("listing/other.html", "<h1>other</h1>");
    let large = fixture.workspace.join("large.bin");
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&large)
        .expect("large");
    file.set_len(crate::preview::paths::MAX_FILE_BYTES + 1)
        .expect("sparse");
    let manager = PreviewManager::new();
    let opened = fixture.open(&manager, "index");
    let port = port_of(&opened);
    let prefix = format!("/p/{}/", opened.preview_id);
    let sub = request(port, "GET", &format!("{prefix}sub/"));
    assert_eq!(sub.status, 200);
    assert!(sub.text().contains("<h1>sub</h1>"));
    assert_eq!(
        request(port, "GET", &format!("{prefix}listing/")).status,
        404
    );
    assert_eq!(
        request(port, "GET", &format!("{prefix}large.bin")).status,
        413
    );
}

#[test]
fn stale_and_malformed_requests_get_generic_errors() {
    let (_fixture, _manager, _opened, port, target) = preview_fixture("stale");
    let malformed = "POST /p/not-a-token/index.html HTTP/1.1\r\nHost: x\r\n\r\n";
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connect");
    std::io::Write::write_all(&mut stream, malformed.as_bytes()).expect("write");
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut stream, &mut bytes).expect("read");
    let response = super::parse_response(&bytes);
    assert_eq!(response.status, 405);
    let bad_target = request(port, "GET", "/not-a-preview-path");
    assert_eq!(bad_target.status, 404);
    assert!(!target.is_empty());
    let _ = Path::new(".");
}
