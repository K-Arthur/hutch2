mod support;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::Receiver;

use crossterm::event::{KeyCode, KeyModifiers};
use hutch_tui::api_work;
use hutch_tui::app::{App, Focus, Screen};
use hutch_tui::channel::DaemonClient;
use hutch_tui::events::{AppEvent, WorkerCommand};
use hutch_tui::model::{Problem, RunSummary};
use hutch_tui::ui;
use hutch_tui::work::export::{ExportSessionRequest, ExportedFile};
use serde_json::Value;

use support::t3::*;
use support::*;

fn public_app() -> (App, Receiver<WorkerCommand>) {
    let mut app = t3_app();
    let (run, detail) = chat_run(
        "run-1",
        "default",
        "Compare desks",
        "completed",
        true,
        "2026-12-15T12:00:00.000Z",
    );
    app.runs = vec![run];
    app.work.details.insert("run-1".into(), detail);
    app.screen = Screen::Chat;
    app.focus = Focus::Composer;
    app.active_chat_id = "main".into();
    wired(app)
}

fn export_command(
    rx: &Receiver<WorkerCommand>,
) -> (
    String,
    String,
    String,
    Vec<String>,
    String,
    bool,
    Option<String>,
    std::path::PathBuf,
) {
    drain(rx)
        .into_iter()
        .find_map(|command| match command {
            WorkerCommand::ExportSession {
                chat_id,
                title,
                kind,
                run_ids,
                format,
                allow_live_private,
                destination,
                app_data,
            } => Some((
                chat_id,
                title,
                kind,
                run_ids,
                format,
                allow_live_private,
                destination,
                app_data,
            )),
            _ => None,
        })
        .expect("export command")
}

fn open_palette(app: &mut App, query: &str) {
    press_mod(app, KeyCode::Char('k'), KeyModifiers::CONTROL);
    type_text(app, query);
    press(app, KeyCode::Enter);
}

#[test]
fn palette_export_markdown_sends_the_current_chat() {
    let (mut app, rx) = public_app();
    let entries = app.palette_entries("export this chat");
    assert!(
        entries
            .iter()
            .any(|(label, _)| label == "Export this chat as Markdown")
    );
    assert!(
        entries
            .iter()
            .any(|(label, _)| label == "Export this chat as JSON")
    );
    open_palette(&mut app, "export this chat as markdown");
    let (chat_id, title, kind, run_ids, format, allow_live, destination, app_data) =
        export_command(&rx);
    assert_eq!(chat_id, "main");
    assert_eq!(title, "Main chat");
    assert_eq!(kind, "main");
    assert_eq!(run_ids, vec!["run-1".to_string()]);
    assert_eq!(format, "markdown");
    assert!(!allow_live);
    assert!(destination.is_none());
    assert_eq!(app_data, app.app_data);
}

#[test]
fn palette_export_json_sends_json_format() {
    let (mut app, rx) = public_app();
    open_palette(&mut app, "export this chat as json");
    let (_, _, _, run_ids, format, _, _, _) = export_command(&rx);
    assert_eq!(format, "json");
    assert_eq!(run_ids, vec!["run-1".to_string()]);
}

#[test]
fn slash_export_accepts_an_optional_destination() {
    let (mut app, rx) = public_app();
    app.composer = "/export json /tmp/desk notes.json".into();
    press(&mut app, KeyCode::Enter);
    let (_, _, _, _, format, _, destination, _) = export_command(&rx);
    assert_eq!(format, "json");
    assert_eq!(destination.as_deref(), Some("/tmp/desk notes.json"));
}

#[test]
fn slash_export_popover_runs_markdown_by_default() {
    let (mut app, rx) = public_app();
    type_text(&mut app, "/export");
    let mention = app.active_mention().expect("slash popover");
    assert!(mention.commands.iter().any(|(cmd, _)| *cmd == "/export md"));
    assert!(
        mention
            .commands
            .iter()
            .any(|(cmd, _)| *cmd == "/export json")
    );
    press(&mut app, KeyCode::Enter);
    let (_, _, _, _, format, _, destination, _) = export_command(&rx);
    assert_eq!(format, "markdown");
    assert!(destination.is_none());
}

#[test]
fn private_chat_without_a_live_run_refuses_export() {
    let mut app = t3_app();
    app.screen = Screen::PrivateChat;
    app.focus = Focus::Composer;
    let (mut app, rx) = wired(app);
    app.composer = "/export md".into();
    press(&mut app, KeyCode::Enter);
    assert!(
        drain(&rx).is_empty(),
        "private refusal must not call the daemon"
    );
    assert_eq!(
        app.notice.as_deref(),
        Some("Private chats are not saved; nothing to export")
    );
}

#[test]
fn live_private_run_exports_from_memory_with_the_opt_in_flag() {
    let mut app = t3_app();
    app.screen = Screen::PrivateChat;
    app.focus = Focus::Composer;
    app.private.run = Some(RunSummary {
        id: "private-1".into(),
        state: "running".into(),
        terminal: false,
        prompt: "private question".into(),
        ..RunSummary::default()
    });
    let (mut app, rx) = wired(app);
    open_palette(&mut app, "export this chat as markdown");
    let (chat_id, title, kind, run_ids, format, allow_live, _, _) = export_command(&rx);
    assert_eq!(chat_id, "private");
    assert_eq!(title, "Private chat");
    assert_eq!(kind, "chat");
    assert_eq!(run_ids, vec!["private-1".to_string()]);
    assert_eq!(format, "markdown");
    assert!(allow_live);
}

#[test]
fn exported_event_reports_the_exact_path_in_the_notice_and_frame() {
    let (mut app, _rx) = public_app();
    app.update(AppEvent::Exported {
        format: "markdown".into(),
        result: Ok(ExportedFile {
            path: "/tmp/exports/desk.md".into(),
            format: "markdown".into(),
            bytes: 120,
            record_count: 4,
        }),
    });
    let notice = app.notice.clone().expect("notice");
    assert!(notice.contains("/tmp/exports/desk.md"), "{notice}");
    assert!(notice.contains("4 records"), "{notice}");
    let frame = text(&ui::render(&app, 120, 40));
    assert!(frame.contains("/tmp/exports/desk.md"), "{frame}");
    app.update(AppEvent::Exported {
        format: "json".into(),
        result: Err(Problem::new(503, "scrub_unavailable", "scrub failed")),
    });
    let error_notice = app.notice.clone().expect("error notice");
    assert!(error_notice.contains("export failed"), "{error_notice}");
    assert!(error_notice.contains("scrub failed"), "{error_notice}");
}

fn read_http_request(stream: &mut std::net::TcpStream) -> String {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let read = stream.read(&mut chunk).expect("read");
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
        let text = String::from_utf8_lossy(&buffer);
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("Content-Length: "))
                .and_then(|value| value.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if body.len() >= length {
                break;
            }
        }
    }
    String::from_utf8_lossy(&buffer).to_string()
}

#[test]
fn worker_request_posts_the_export_body_to_the_daemon_route() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .expect("timeout");
        let request = read_http_request(&mut stream);
        let (head, body) = request.split_once("\r\n\r\n").expect("split");
        assert!(head.starts_with("POST /v1/exports/transcript "), "{head}");
        let body: Value = serde_json::from_str(body).expect("json body");
        assert_eq!(body.get("format").and_then(Value::as_str), Some("markdown"));
        assert_eq!(
            body.pointer("/session/id").and_then(Value::as_str),
            Some("main")
        );
        assert_eq!(
            body.get("run_ids").and_then(Value::as_array).map(Vec::len),
            Some(1)
        );
        assert_eq!(
            body.get("allow_live_private").and_then(Value::as_bool),
            Some(false)
        );
        let response = r##"{"content":"# Desk\n","filename":"desk.md","record_count":2,"content_type":"text/markdown; charset=utf-8"}"##;
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
            response.len()
        );
        stream.write_all(reply.as_bytes()).expect("write");
    });
    let client = DaemonClient::new("127.0.0.1", port, "test-token");
    let run_ids = vec!["run-1".to_string()];
    let request = ExportSessionRequest {
        chat_id: "main",
        title: "Main chat",
        kind: "main",
        run_ids: &run_ids,
        format: "markdown",
        allow_live_private: false,
    };
    let response = api_work::export_session(&client, &request).expect("response");
    assert_eq!(
        response.get("filename").and_then(Value::as_str),
        Some("desk.md")
    );
    server.join().expect("server thread");
}
