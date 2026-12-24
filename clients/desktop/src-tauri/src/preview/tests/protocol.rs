use std::path::Path;

use super::super::inject::inject_bridge;
use super::super::mime::{content_type, is_html};

#[test]
fn mime_allowlist_maps_extensions_case_insensitively_and_falls_back_inertly() {
    let cases = [
        ("page.HTML", "text/html; charset=utf-8"),
        ("page.htm", "text/html; charset=utf-8"),
        ("style.css", "text/css; charset=utf-8"),
        ("app.js", "text/javascript; charset=utf-8"),
        ("module.mjs", "text/javascript; charset=utf-8"),
        ("data.json", "application/json; charset=utf-8"),
        ("icon.svg", "image/svg+xml"),
        ("desk.png", "image/png"),
        ("photo.JPG", "image/jpeg"),
        ("photo.jpeg", "image/jpeg"),
        ("anim.gif", "image/gif"),
        ("photo.webp", "image/webp"),
        ("photo.avif", "image/avif"),
        ("favicon.ico", "image/x-icon"),
        ("font.woff", "font/woff"),
        ("font.woff2", "font/woff2"),
        ("font.ttf", "font/ttf"),
        ("font.otf", "font/otf"),
        ("notes.txt", "text/plain; charset=utf-8"),
        ("readme.md", "text/plain; charset=utf-8"),
        ("archive.zip", "application/octet-stream"),
        ("noext", "application/octet-stream"),
    ];
    for (path, expected) in cases {
        assert_eq!(content_type(Path::new(path)), expected, "{path}");
    }
    assert!(is_html(Path::new("A.HtM")));
    assert!(!is_html(Path::new("script.html.js")));
}

#[test]
fn bridge_injection_prefers_head_then_body_then_append_and_preserves_bytes() {
    let with_head = inject_bridge(b"<html><HEAD></head><body>x</body></html>");
    let text = String::from_utf8(with_head).expect("utf8");
    let script_at = text.find("data-hutch-preview").expect("bridge");
    let head_at = text.find("</head>").expect("head close");
    assert!(script_at < head_at);
    assert!(text.contains("external-link"));
    assert!(!text.contains("__TAURI__"));

    let with_body = String::from_utf8(inject_bridge(b"<p>x</p></body>")).expect("utf8");
    assert!(with_body.find("data-hutch-preview").unwrap() < with_body.find("</body>").unwrap());
    let appended = String::from_utf8(inject_bridge(b"<p>x</p>")).expect("utf8");
    assert!(appended.starts_with("<p>x</p>"));
    assert!(appended.contains("data-hutch-preview"));

    let binary = vec![0xff, 0xfe, b'<', b'/', b'h', b'e', b'a', b'd', b'>'];
    let injected = inject_bridge(&binary);
    assert_eq!(&injected[..2], &[0xff, 0xfe]);
    assert!(injected.windows(18).any(|w| w == b"data-hutch-preview"));
}
