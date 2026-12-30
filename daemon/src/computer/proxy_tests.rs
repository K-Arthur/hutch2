//! Tests for the browser egress proxy: allowlisted hosts pass, a host outside
//! the allowlist and a private address without a private entry are refused.

use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::super::proxy_policy::{entry_covers, ip_is_private};
use super::BrowserProxy;
use crate::json::Json;

fn write_policy(dir: &std::path::Path, host: &str, private: bool, auto_allow: bool) {
    let workspace = dir.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let config = Json::object(vec![
        ("policy_version", Json::string("1.1.0")),
        (
            "workspace",
            Json::string(workspace.to_string_lossy().to_string()),
        ),
        ("park_ttl_seconds", Json::from(60u64)),
        ("barred_classes", Json::Array(vec![Json::string("sign")])),
        (
            "allowlists",
            Json::object(vec![
                ("paths", Json::Array(Vec::new())),
                ("commands", Json::Array(Vec::new())),
                (
                    "domains",
                    Json::Array(vec![Json::object(vec![
                        ("id", Json::string("site")),
                        ("value", Json::string(host)),
                        ("private", Json::from(private)),
                        ("include_subdomains", Json::from(false)),
                        ("auto_allow", Json::from(auto_allow)),
                    ])]),
                ),
            ]),
        ),
        ("caps", Json::object(Vec::new())),
        ("profile_by_bot", Json::object(Vec::new())),
    ]);
    std::fs::write(dir.join("policy/policy.json"), config.to_string()).expect("policy");
}

fn write_agent_sites(dir: &std::path::Path, sites: &[&str]) {
    use crate::bots::config::{AllowedDomain, BotConfig, MemoryConfig, Schedule, save};
    let domains = sites
        .iter()
        .map(|site| AllowedDomain {
            value: site.to_string(),
            include_subdomains: false,
            added_at: "2026-12-20T00:00:00Z".to_string(),
        })
        .collect();
    let config = BotConfig {
        id: "alpha".to_string(),
        name: "Alpha".to_string(),
        face: "robot".to_string(),
        job_description: "browses".to_string(),
        persona: String::new(),
        tools: vec!["hutch.computer_open".to_string()],
        workspace: dir.join("workspace").to_string_lossy().to_string(),
        schedule: Schedule::Manual,
        triggers: Vec::new(),
        memory: MemoryConfig::default(),
        origin: Default::default(),
        delegates: Vec::new(),
        allowed_domains: domains,
    };
    save(dir, &config).expect("agent config");
}

fn policy_dir(name: &str, host: &str, private: bool, auto_allow: bool) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "hutch-proxy-{name}-{}-{}",
        std::process::id(),
        crate::time::unix_millis()
    ));
    std::fs::create_dir_all(dir.join("policy")).expect("policy dir");
    write_policy(&dir, host, private, auto_allow);
    write_agent_sites(&dir, &[host]);
    dir
}

fn target(reply: &'static str) -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("target bind");
    let port = listener.local_addr().expect("addr").port();
    let count = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            seen.fetch_add(1, Ordering::SeqCst);
            let mut stream = stream;
            let mut buffer = [0u8; 2048];
            let _ = stream.read(&mut buffer);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                reply.len(),
                reply
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (port, count)
}

fn through(proxy: &BrowserProxy, request: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", proxy.port())).expect("connect proxy");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    stream.write_all(request.as_bytes()).expect("write");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read");
    response
}

#[test]
fn an_allowlisted_host_is_forwarded_and_any_other_host_is_refused() {
    let (port, seen) = target("target-ok");
    let dir = policy_dir("allow", "127.0.0.1", true, true);
    let proxy = BrowserProxy::start(dir.clone(), "alpha".to_string()).expect("proxy");
    let allowed = through(
        &proxy,
        &format!("GET http://127.0.0.1:{port}/ok HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"),
    );
    assert!(allowed.starts_with("HTTP/1.1 200 OK"), "{allowed}");
    assert!(allowed.ends_with("target-ok"), "{allowed}");
    let denied = through(
        &proxy,
        &format!("GET http://localhost:{port}/no HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n"),
    );
    assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
    assert_eq!(
        seen.load(Ordering::SeqCst),
        1,
        "the denied host was reached"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_asking_host_needs_an_approved_action_in_this_session() {
    let (port, seen) = target("granted");
    let dir = policy_dir("asking", "127.0.0.1", true, false);
    let proxy = BrowserProxy::start(dir.clone(), "alpha".to_string()).expect("proxy");
    let request =
        format!("GET http://127.0.0.1:{port}/ok HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    let denied = through(&proxy, &request);
    assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
    assert_eq!(seen.load(Ordering::SeqCst), 0);
    proxy.allow_host("127.0.0.1");
    let allowed = through(&proxy, &request);
    assert!(allowed.starts_with("HTTP/1.1 200 OK"), "{allowed}");
    assert_eq!(seen.load(Ordering::SeqCst), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_private_address_needs_a_private_allowlist_entry() {
    let (port, seen) = target("never");
    let dir = policy_dir("private", "127.0.0.1", false, true);
    let proxy = BrowserProxy::start(dir.clone(), "alpha".to_string()).expect("proxy");
    let denied = through(
        &proxy,
        &format!("GET http://127.0.0.1:{port}/no HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"),
    );
    assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
    assert_eq!(
        seen.load(Ordering::SeqCst),
        0,
        "a private target was reached"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_connect_tunnel_is_opened_only_for_an_allowlisted_host() {
    let (port, _) = target("ignored");
    let dir = policy_dir("connect", "127.0.0.1", true, true);
    let proxy = BrowserProxy::start(dir.clone(), "alpha".to_string()).expect("proxy");
    let denied = through(
        &proxy,
        &format!("CONNECT localhost:{port} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n"),
    );
    assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
    let mut stream = TcpStream::connect(("127.0.0.1", proxy.port())).expect("connect proxy");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    let connect = format!("CONNECT 127.0.0.1:{port} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    stream.write_all(connect.as_bytes()).expect("write");
    let mut line = [0u8; 64];
    let read = stream.read(&mut line).expect("read");
    let text = String::from_utf8_lossy(&line[..read]);
    assert!(
        text.starts_with("HTTP/1.1 200 Connection Established"),
        "{text}"
    );
    drop(stream);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn private_addresses_and_subdomain_patterns_are_classified() {
    for private in [
        "127.0.0.1",
        "10.0.0.1",
        "172.16.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "0.0.0.0",
        "0.0.0.1",
        "100.64.0.1",
        "240.0.0.1",
        "::1",
        "::ffff:127.0.0.1",
        "fc00::1",
        "fe80::1",
    ] {
        let ip: IpAddr = private.parse().expect("ip");
        assert!(ip_is_private(ip), "{private} was not private");
    }
    for public in ["8.8.8.8", "1.1.1.1", "2606:4700:4700::1111"] {
        let ip: IpAddr = public.parse().expect("ip");
        assert!(!ip_is_private(ip), "{public} was private");
    }
    let entry = hutch_policy::DomainEntry {
        id: "x".to_string(),
        value: "example.com".to_string(),
        classes: Vec::new(),
        auto_allow: true,
        private: false,
        include_subdomains: true,
    };
    assert!(entry_covers(&entry, "example.com"));
    assert!(entry_covers(&entry, "a.example.com"));
    assert!(!entry_covers(&entry, "notexample.com"));
}

#[test]
fn a_site_must_be_on_both_the_agent_grant_and_the_policy() {
    let (port, seen) = target("narrowed");
    let dir = policy_dir("both-lists", "127.0.0.1", true, true);
    write_agent_sites(&dir, &["docs.python.org"]);
    let proxy = BrowserProxy::start(dir.clone(), "alpha".to_string()).expect("proxy");
    let request =
        format!("GET http://127.0.0.1:{port}/no HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    let denied = through(&proxy, &request);
    assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
    assert!(
        denied.contains("not in the assistant's allowed sites"),
        "{denied}"
    );
    assert_eq!(seen.load(Ordering::SeqCst), 0);
    drop(proxy);

    write_agent_sites(&dir, &["127.0.0.1"]);
    let proxy = BrowserProxy::start(dir.clone(), "alpha".to_string()).expect("proxy");
    let allowed = through(&proxy, &request);
    assert!(allowed.starts_with("HTTP/1.1 200 OK"), "{allowed}");
    assert_eq!(seen.load(Ordering::SeqCst), 1);
    drop(proxy);

    write_policy(&dir, "shop.example.com", false, true);
    write_agent_sites(&dir, &["127.0.0.1"]);
    let proxy = BrowserProxy::start(dir.clone(), "alpha".to_string()).expect("proxy");
    let denied = through(&proxy, &request);
    assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
    assert!(denied.contains("not in the allowed domains"), "{denied}");
    assert_eq!(seen.load(Ordering::SeqCst), 1);
    drop(proxy);

    let missing = BrowserProxy::start(dir.clone(), "nobody".to_string()).expect("proxy");
    let denied = through(&missing, &request);
    assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
    assert!(denied.contains("no allowed sites"), "{denied}");
    let _ = std::fs::remove_dir_all(dir);
}
