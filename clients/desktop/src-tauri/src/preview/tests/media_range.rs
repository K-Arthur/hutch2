use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use super::{Fixture, HttpResponse, parse_response, port_of};
use crate::preview::PreviewManager;

fn request_with_range(port: u16, method: &str, target: &str, range: Option<&str>) -> HttpResponse {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect preview server");
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .expect("timeout");
    let range_hdr = range
        .map(|value| format!("Range: {value}\r\n"))
        .unwrap_or_default();
    let raw = format!(
        "{method} {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n{range_hdr}Connection: close\r\n\r\n"
    );
    stream.write_all(raw.as_bytes()).expect("write request");
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).expect("read response");
    parse_response(&bytes)
}

#[test]
fn serves_video_with_range_206_and_revokes_token_on_close() {
    let fixture = Fixture::new("media-range");
    let payload: Vec<u8> = (0u8..100).collect();
    fixture.write("clips/sample.mp4", &payload);
    fixture.write(
        "clips/captions.vtt",
        "WEBVTT\n\n00:00.000 --> 00:01.000\nHi\n",
    );
    let manager = PreviewManager::new();

    let opened = manager
        .open_media(&fixture.app_data, "clips/sample.mp4")
        .expect("media opens");
    let port = port_of(&opened);
    let prefix = format!("http://127.0.0.1:{port}");
    let target = opened.url.strip_prefix(&prefix).unwrap();

    let full = request_with_range(port, "GET", target, None);
    assert_eq!(full.status, 200);
    assert_eq!(full.header("content-type"), "video/mp4");
    assert_eq!(full.header("accept-ranges"), "bytes");
    assert_eq!(full.body, payload);

    let slice = request_with_range(port, "GET", target, Some("bytes=10-25"));
    assert_eq!(slice.status, 206);
    assert_eq!(slice.header("content-range"), "bytes 10-25/100");
    assert_eq!(slice.header("content-length"), "16");
    assert_eq!(slice.body, &payload[10..=25]);

    let open_end = request_with_range(port, "GET", target, Some("bytes=90-"));
    assert_eq!(open_end.status, 206);
    assert_eq!(open_end.header("content-range"), "bytes 90-99/100");
    assert_eq!(open_end.body, &payload[90..]);

    let suffix = request_with_range(port, "GET", target, Some("bytes=-8"));
    assert_eq!(suffix.status, 206);
    assert_eq!(suffix.header("content-range"), "bytes 92-99/100");
    assert_eq!(suffix.body, &payload[92..]);

    let bad = request_with_range(port, "GET", target, Some("bytes=200-250"));
    assert_eq!(bad.status, 416);
    assert_eq!(bad.header("content-range"), "bytes */100");

    let vtt = manager
        .open_media(&fixture.app_data, "clips/captions.vtt")
        .expect("vtt opens");
    let vtt_target = vtt.url.strip_prefix(&prefix).unwrap();
    let vtt_resp = request_with_range(port, "GET", vtt_target, None);
    assert_eq!(vtt_resp.status, 200);
    assert_eq!(vtt_resp.header("content-type"), "text/vtt; charset=utf-8");

    assert!(manager.close(&opened.preview_id));
    let revoked = request_with_range(port, "GET", target, None);
    assert_eq!(revoked.status, 404);
    manager.shutdown();
}

#[test]
fn rejects_traversal_and_non_media_targets() {
    let fixture = Fixture::new("media-refusal");
    fixture.write("notes.md", "plain text");
    let manager = PreviewManager::new();

    let trav = manager.open_media(&fixture.app_data, "../etc/passwd");
    assert!(trav.is_err());

    let non_media = manager.open_media(&fixture.app_data, "notes.md");
    assert_eq!(non_media.unwrap_err().code, "not_media");
    manager.shutdown();
}
