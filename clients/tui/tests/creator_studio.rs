use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use hutch_tui::app::{App, Screen};
use hutch_tui::channel::DaemonClient;
use hutch_tui::events::{AppEvent, InputEvent, WorkerCommand};
use hutch_tui::ui::render;
use hutch_tui::work::creator::{
    CreatorJob, CreatorPane, CreatorQueueItem, CreatorSnapshot, CreatorWorkflow,
};
use hutch_tui::worker;
use serde_json::json;

fn buffer_text(app: &App, w: usize, h: usize) -> String {
    let buf = render(app, w, h);
    let mut out = String::new();
    for y in 0..h {
        for x in 0..w {
            if let Some(cell) = buf.get(x, y) {
                out.push(cell.ch);
            }
        }
        out.push('\n');
    }
    out
}

fn job(id: &str, output: &str, state: &str, percent: f64, encoder: &str) -> CreatorJob {
    let running = state == "rendering";
    CreatorJob {
        job_id: id.into(),
        output: output.into(),
        state: state.into(),
        percent,
        fps: if running { 86.4 } else { 0.0 },
        eta_seconds: if running { 3.0 } else { 0.0 },
        encoder: encoder.into(),
        error: String::new(),
        verified: state == "completed",
    }
}

fn post(item_id: &str, platform: &str, state: &str, title: &str, when: &str) -> CreatorQueueItem {
    CreatorQueueItem {
        plan_id: "plan_1".into(),
        campaign: "Launch".into(),
        item_id: item_id.into(),
        platform: platform.into(),
        state: state.into(),
        approval_state: "pending".into(),
        title: title.into(),
        scheduled_for: when.into(),
        media_path: String::new(),
        content_hash: String::new(),
        publish_mode: String::new(),
        failure: String::new(),
    }
}

fn sample_snapshot() -> CreatorSnapshot {
    let mut scheduled = post(
        "item_yt",
        "youtube_short",
        "scheduled",
        "Product launch cut",
        "2026-12-28T17:00:00Z",
    );
    scheduled.media_path = "renders/launch-short.mp4".into();
    scheduled.content_hash = "sha256:abc".into();
    CreatorSnapshot {
        jobs: vec![
            job(
                "job_1",
                "renders/launch-short.mp4",
                "rendering",
                67.0,
                "h264_nvenc",
            ),
            job("job_2", "renders/cut.mp4", "completed", 100.0, "copy"),
        ],
        queue: vec![
            scheduled,
            post(
                "item_ig",
                "instagram_reel",
                "draft",
                "Behind the build reel",
                "2026-12-29T17:00:00Z",
            ),
        ],
        workflows: vec![CreatorWorkflow {
            id: "launch_pipeline".into(),
            name: "Launch pipeline".into(),
            stages: vec!["Script".into(), "Cut".into(), "Schedule".into()],
        }],
        project_count: 1,
    }
}

#[test]
fn creator_screen_renders_cleanly_at_80x24_and_120x40_and_updates_via_sse() {
    let mut app = App::new(true);
    app.open_creator(Some(CreatorPane::Jobs));
    app.apply_creator_snapshot(Ok(sample_snapshot()));

    let wide = buffer_text(&app, 120, 40);
    assert!(wide.contains("CREATOR STUDIO") && wide.contains("h264_nvenc"));
    assert!(buffer_text(&app, 80, 24).contains("CREATOR STUDIO"));

    app.apply_creator_media_event(
        "media.job",
        &json!({
            "job_id": "job_1",
            "output": "renders/launch-short.mp4",
            "state": "completed",
            "percent": 100.0,
            "encoder": "h264_nvenc",
            "verification": { "ok": true }
        }),
    );
    assert!(!app.work.creator.has_active_jobs());
    let after = buffer_text(&app, 120, 40);
    assert!(after.contains("100%") && after.contains("verified"));

    app.handle_input(InputEvent::Key(KeyEvent::new(
        KeyCode::Char('2'),
        KeyModifiers::NONE,
    )));
    let queue_text = buffer_text(&app, 120, 40);
    assert!(
        queue_text.contains("Product launch cut") && queue_text.contains("Behind the build reel")
    );

    while app.work.creator.state_filter_name() != "draft" {
        app.handle_input(InputEvent::Key(KeyEvent::new(
            KeyCode::Char('f'),
            KeyModifiers::NONE,
        )));
    }
    let filtered = app.work.creator.filtered_queue();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].item_id, "item_ig");

    app.execute_creator_slash("/studio workflows");
    assert_eq!(app.screen, Screen::Creator);
    assert_eq!(app.work.creator.pane, CreatorPane::Workflows);
    assert!(buffer_text(&app, 120, 40).contains("Launch pipeline"));

    let palette = app.palette_entries("creator");
    assert_eq!(
        palette.len(),
        8,
        "four original Creator entries plus plan, check, NLE and hard-no"
    );
}

#[test]
fn worker_makes_zero_creator_requests_while_idle_and_lazy_loads_on_open() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind mock daemon");
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_srv = Arc::clone(&hits);

    let server = thread::spawn(move || {
        let _ = listener.set_nonblocking(false);
        for stream in listener.incoming().take(3).flatten() {
            hits_srv.fetch_add(1, Ordering::SeqCst);
            let mut s = stream;
            let mut buf = [0u8; 1024];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let body = if req.contains("/v1/media/jobs") {
                json!({ "jobs": [] }).to_string()
            } else if req.contains("/v1/media/projects") {
                json!({ "projects": [] }).to_string()
            } else {
                json!({ "plans": [], "workflows": [] }).to_string()
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = s.write_all(resp.as_bytes());
        }
    });

    let client = DaemonClient::new("127.0.0.1", port, "tok");
    let (tx, rx) = std::sync::mpsc::channel();
    let cmd_tx = worker::spawn_worker(client, tx);

    // Stay idle: MUST be 0 req/s
    thread::sleep(Duration::from_millis(200));
    assert_eq!(hits.load(Ordering::SeqCst), 0, "idle worker must not poll");

    // Explicit CreatorRefresh lazily fetches jobs, projects, overview
    cmd_tx.send(WorkerCommand::CreatorRefresh).unwrap();
    let event = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(matches!(event, AppEvent::CreatorSnapshot(Ok(_))));
    assert_eq!(hits.load(Ordering::SeqCst), 3);

    cmd_tx.send(WorkerCommand::Stop).unwrap();
    let _ = server.join();
}
