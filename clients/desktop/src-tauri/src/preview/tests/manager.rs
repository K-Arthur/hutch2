use std::fs;

use super::{Fixture, open_port, port_of, request};

use crate::preview::{PreviewError, PreviewManager, validate_external_url};

fn open_error(manager: &PreviewManager, fixture: &Fixture, id: &str) -> PreviewError {
    manager
        .open(&fixture.app_data, id, std::sync::Arc::new(|_, _, _| {}))
        .expect_err("preview refused")
}

#[test]
fn manager_refuses_missing_workspace_and_outside_or_non_html_entries() {
    let fixture = Fixture::new("refusals");
    let manager = PreviewManager::new();
    let html = fixture.write("inside.html", "<h1>ok</h1>");
    fixture.attach("inside", "inside.html", &html);
    fs::write(fixture.workspace.join("inside.md"), "# draft").expect("md");
    let markdown = fixture.workspace.join("inside.md");
    fixture.attach("markdown", "inside.md", &markdown);
    let outside_path = fixture.root.join("outside.html");
    fs::write(&outside_path, "<h1>secret</h1>").expect("outside");
    fixture.attach("outside", "outside.html", &outside_path);

    let error = open_error(&manager, &fixture, "markdown");
    assert_eq!(error.code, "not_previewable");
    let error = open_error(&manager, &fixture, "draft-run-1");
    assert_eq!(error.code, "not_previewable");
    let error = open_error(&manager, &fixture, "unknown");
    assert_eq!(error.code, "missing");
    let error = open_error(&manager, &fixture, "outside");
    assert_eq!(error.code, "outside_workspace");
    assert!(error.message.contains("Only files inside your workspace"));

    fs::remove_file(fixture.app_data.join("policy/policy.json")).expect("remove policy");
    let error = open_error(&manager, &fixture, "inside");
    assert_eq!(error.code, "no_workspace");
    assert_eq!(error.message, "Choose a workspace folder first.");
}

#[test]
fn source_text_reads_confined_html_and_refuses_bad_bytes_or_paths() {
    let fixture = Fixture::new("source");
    let manager = PreviewManager::new();
    let html = fixture.write("page.html", "<p>hello</p>\n");
    fixture.attach("page", "page.html", &html);
    assert_eq!(
        manager
            .source_text(&fixture.app_data, "page")
            .expect("source"),
        "<p>hello</p>\n"
    );
    let binary = fixture.write("binary.html", [0xff, 0xfe, 0x00, 0x41]);
    fixture.attach("binary", "binary.html", &binary);
    let error = manager
        .source_text(&fixture.app_data, "binary")
        .expect_err("non utf8");
    assert_eq!(error.code, "not_utf8");
    let outside = fixture.root.join("secret.html");
    fs::write(&outside, "secret").expect("outside");
    fixture.attach("outside", "secret.html", &outside);
    let error = manager
        .source_text(&fixture.app_data, "outside")
        .expect_err("outside");
    assert_eq!(error.code, "outside_workspace");
}

#[test]
fn preview_tokens_close_expire_and_shutdown_cleanly() {
    let fixture = Fixture::new("tokens");
    let manager = PreviewManager::new();
    let one = fixture.write("one.html", "<h1>one</h1>");
    let two = fixture.write("two.html", "<h1>two</h1>");
    fixture.attach("one", "one.html", &one);
    fixture.attach("two", "two.html", &two);
    let first = fixture.open(&manager, "one");
    let second = fixture.open(&manager, "two");
    let port = port_of(&first);
    assert_eq!(port, port_of(&second), "previews share one loopback server");
    let (_, target) = open_port(port, &first);
    assert_eq!(request(port, "GET", &target).status, 200);
    assert!(manager.close(&first.preview_id));
    assert!(!manager.close(&first.preview_id));
    assert_eq!(request(port, "GET", &target).status, 404);
    let (_, second_target) = open_port(port, &second);
    assert_eq!(request(port, "GET", &second_target).status, 200);
    assert!(manager.force_expire(&second.preview_id));
    assert_eq!(request(port, "GET", &second_target).status, 404);
    manager.shutdown();
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());
    assert!(manager.open_in_browser("missing").is_err());
}

#[test]
fn open_in_browser_refuses_deleted_files_without_spawning_an_opener() {
    let fixture = Fixture::new("browser");
    let manager = PreviewManager::new();
    let html = fixture.write("open.html", "<h1>open</h1>");
    fixture.attach("open", "open.html", &html);
    let opened = fixture.open(&manager, "open");
    fs::remove_file(&html).expect("remove");
    assert!(manager.open_in_browser(&opened.preview_id).is_err());
    assert!(manager.open_in_browser("unknown").is_err());
}

#[test]
fn external_url_validation_stays_on_plain_http_and_https() {
    assert_eq!(
        validate_external_url(" https://example.com/a?b=1 ").expect("https"),
        "https://example.com/a?b=1"
    );
    assert_eq!(
        validate_external_url("http://localhost:8080/x").expect("http"),
        "http://localhost:8080/x"
    );
    for bad in [
        "",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "data:text/html,hi",
        "ftp://example.com/a",
        "https://user:pass@example.com/",
        "https://example.com/\nX",
        "https://example.com/a\\b",
        "https://",
    ] {
        assert!(validate_external_url(bad).is_err(), "accepted {bad:?}");
    }
}
