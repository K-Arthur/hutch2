//! Unit tests for the loopback daemon transport in `daemon_client.rs`.

use super::*;
use std::net::TcpListener;
use std::thread;

#[test]
fn only_loopback_http_addresses_parse() {
    assert!(DaemonAddress::parse("http://127.0.0.1:8787").is_ok());
    assert!(DaemonAddress::parse("http://localhost:8787/").is_ok());
    assert!(DaemonAddress::parse("https://127.0.0.1:8787").is_err());
    assert!(DaemonAddress::parse("http://192.168.1.5:8787").is_err());
    assert!(DaemonAddress::parse("http://127.0.0.1").is_err());
    assert!(DaemonAddress::parse("http://127.0.0.1:0").is_err());
}

#[test]
fn pairing_payload_is_strict_and_loopback_only() {
    let parsed =
        parse_pairing_payload("hutch-pairing-v1|http://127.0.0.1:8787|0123456789abcdef|CODE123456")
            .expect("payload");
    assert_eq!(parsed.0, "http://127.0.0.1:8787");
    assert_eq!(parsed.1, "0123456789abcdef");
    assert_eq!(parsed.2, "CODE123456");
    assert!(parse_pairing_payload("wrong|a|b|c").is_err());
    assert!(parse_pairing_payload("hutch-pairing-v1|http://10.0.0.2:8787|a|b").is_err());
    assert!(parse_pairing_payload("hutch-pairing-v1|http://127.0.0.1:8787|a|").is_err());
    assert!(parse_pairing_payload("hutch-pairing-v1|http://127.0.0.1:8787|a|b|c").is_err());
}

#[test]
fn header_line_breaks_are_rejected() {
    assert!(validate_header_value("Bearer\r\nX-Evil: 1").is_err());
    assert!(validate_header_value("phone-token").is_ok());
    assert!(validate_header_name("X-Hutch-Client").is_ok());
    assert!(validate_header_name("Bad Name").is_err());
}

#[test]
fn request_sends_the_bearer_client_header_and_reads_json() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("listener");
    let port = listener.local_addr().expect("addr").port();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().expect("accept");
        let mut buffer = [0u8; 2048];
        let read = socket.read(&mut buffer).expect("read");
        let request = String::from_utf8_lossy(&buffer[..read]).to_string();
        let reply = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}";
        socket.write_all(reply.as_bytes()).expect("write");
        request
    });
    let base = format!("http://127.0.0.1:{port}");
    let response = request(
        &base,
        "POST",
        "/v1/push/test",
        "channel-token",
        &[("X-Hutch-Client", "android")],
        Some(&json!({"summary": "Proof #1"})),
    )
    .expect("response");
    assert_eq!(response.status, 200);
    assert_eq!(response.body, json!({"ok": true}));
    let request = server.join().expect("server");
    assert!(request.starts_with("POST /v1/push/test HTTP/1.1\r\n"));
    assert!(request.contains("Authorization: Bearer channel-token\r\n"));
    assert!(request.contains("X-Hutch-Client: android\r\n"));
    assert!(request.ends_with("{\"summary\":\"Proof #1\"}"));
}
