use super::*;
use std::io::Write;
use std::net::TcpListener;
use std::sync::atomic::AtomicU64;
use std::thread;

static COUNTER: AtomicU64 = AtomicU64::new(1);

fn serve_once(response: &'static str) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("listener");
    let port = listener.local_addr().expect("addr").port();
    let handle = thread::spawn(move || {
        let (mut socket, _) = listener.accept().expect("accept");
        let mut buffer = [0u8; 4096];
        let read = socket.read(&mut buffer).expect("read");
        socket.write_all(response.as_bytes()).expect("write");
        String::from_utf8_lossy(&buffer[..read]).to_string()
    });
    (format!("http://127.0.0.1:{port}"), handle)
}

fn temp_dir() -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!("hutch-watch-cursors-{}-{id}", std::process::id()))
}

#[test]
fn follows_records_and_stops_on_terminal_state() {
    let response: &'static str = Box::leak(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n\
         event: state\ndata: {\"run_id\":\"run-1\",\"state\":\"running\",\"terminal\":false}\n\n\
         event: record\nid: 9\ndata: {\"seq\":9,\"run_seq\":2,\"type\":\"tool.proposed\"}\n\n\
         event: state\ndata: {\"run_id\":\"run-1\",\"state\":\"completed\",\"terminal\":true}\n\n"
            .to_string()
            .into_boxed_str(),
    );
    let (base, server) = serve_once(response);
    let stop = AtomicBool::new(false);
    let mut events = Vec::new();
    let mut last = 0u32;
    let outcome = follow_once(
        &base,
        "token",
        "run-1",
        0,
        &stop,
        &mut |value| {
            events.push(value);
        },
        &mut last,
    );
    assert_eq!(outcome, StreamOutcome::Terminal);
    assert_eq!(last, 2);
    assert_eq!(events.len(), 3);
    assert_eq!(events[0]["data"]["state"], "running");
    assert_eq!(events[1]["data"]["type"], "tool.proposed");
    assert_eq!(events[2]["data"]["terminal"], true);
    let request = server.join().expect("server");
    assert!(request.contains("GET /v1/runs/run-1/events?after=0 HTTP/1.1"));
    assert!(request.contains("Authorization: Bearer token"));
    assert!(request.contains("Accept: text/event-stream"));
}

#[test]
fn reconnect_uses_the_last_applied_run_sequence() {
    let response: &'static str = Box::leak(
        "HTTP/1.1 200 OK\r\n\r\n\
         event: state\ndata: {\"run_id\":\"run-1\",\"state\":\"running\",\"terminal\":false}\n\n"
            .to_string()
            .into_boxed_str(),
    );
    let (base, server) = serve_once(response);
    let stop = AtomicBool::new(false);
    let mut last = 7u32;
    let _ = follow_once(&base, "token", "run-1", 0, &stop, &mut |_| {}, &mut last);
    let request = server.join().expect("server");
    assert!(request.contains("?after=7 HTTP/1.1"));
}

#[test]
fn non_200_stream_is_a_disconnect() {
    let response: &'static str = Box::leak(
        "HTTP/1.1 401 Unauthorized\r\nContent-Length: 2\r\n\r\n{}"
            .to_string()
            .into_boxed_str(),
    );
    let (base, server) = serve_once(response);
    let stop = AtomicBool::new(false);
    let mut last = 0u32;
    let mut events = Vec::new();
    let outcome = follow_once(
        &base,
        "token",
        "run-1",
        0,
        &stop,
        &mut |value| {
            events.push(value);
        },
        &mut last,
    );
    assert_eq!(outcome, StreamOutcome::Disconnected);
    assert!(events.is_empty());
    let _ = server.join();
    assert_eq!(last, 0);
}

#[test]
fn header_split_across_reads_is_handled() {
    let mut buffer = b"HTTP/1.1 200 OK\r\n".to_vec();
    assert!(take_headers(&buffer).is_none());
    buffer.extend_from_slice(b"\r\nbody");
    let (ok, rest) = take_headers(&buffer).expect("headers");
    assert!(ok);
    assert_eq!(rest, b"body");
}

fn resume_once(
    dir: &std::path::Path,
    response: &'static str,
) -> (Vec<serde_json::Value>, StreamOutcome, String) {
    let cursor = StreamCursor::new(Some(dir.to_path_buf()), "run-1".to_string());
    let (base, server) = serve_once(response);
    let stop = AtomicBool::new(false);
    let mut events = Vec::new();
    let mut last = 0u32;
    let outcome = follow_once_resumable(
        &base,
        "token",
        "run-1",
        0,
        &stop,
        &mut |value| events.push(value),
        &mut last,
        &cursor,
    );
    let request = server.join().expect("server");
    (events, outcome, request)
}

#[test]
fn resume_skips_replayed_sequences_across_restart() {
    let dir = temp_dir();
    crate::cursors::save(&dir, "run-1", 7).expect("seed cursor");
    let first: &'static str = Box::leak(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n\
         event: record\ndata: {\"run_seq\":7,\"type\":\"tool.proposed\"}\n\n\
         event: record\ndata: {\"run_seq\":8,\"type\":\"tool.executed\"}\n\n\
         event: state\ndata: {\"run_id\":\"run-1\",\"state\":\"running\",\"terminal\":false}\n\n"
            .to_string()
            .into_boxed_str(),
    );
    let (events, outcome, request) = resume_once(&dir, first);
    assert_eq!(outcome, StreamOutcome::Disconnected);
    assert!(request.contains("?after=7 HTTP/1.1"), "{request}");
    assert_eq!(events.len(), 2);
    assert_eq!(events[0]["data"]["run_seq"], 8);
    assert_eq!(events[1]["kind"], "state");
    assert_eq!(crate::cursors::load(&dir, "run-1").expect("cursor"), 8);

    // Simulate an app restart: a fresh cursor handle reads the persisted value.
    let second: &'static str = Box::leak(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n\
         event: record\ndata: {\"run_seq\":8,\"type\":\"tool.executed\"}\n\n\
         event: record\ndata: {\"run_seq\":9,\"type\":\"budget.tick\"}\n\n\
         event: state\ndata: {\"run_id\":\"run-1\",\"state\":\"completed\",\"terminal\":true}\n\n"
            .to_string()
            .into_boxed_str(),
    );
    let (resumed_events, outcome, request) = resume_once(&dir, second);
    assert_eq!(outcome, StreamOutcome::Terminal);
    assert!(request.contains("?after=8 HTTP/1.1"), "{request}");
    assert_eq!(resumed_events.len(), 2);
    assert_eq!(resumed_events[0]["data"]["run_seq"], 9);
    assert_eq!(resumed_events[1]["data"]["terminal"], true);
    assert_eq!(crate::cursors::load(&dir, "run-1").expect("cursor"), 9);
    let _ = std::fs::remove_dir_all(dir);
}
