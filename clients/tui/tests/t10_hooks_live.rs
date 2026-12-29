//! Webhook tokens made and removed through the terminal's calls, against a
//! running daemon (run with --ignored). Start `hutch-daemon serve` with the
//! pinned ZeroClaw and an assistant `alpha` with a webhook trigger on
//! `/deploy`, then set HUTCH_TUI_LIVE_PORT and HUTCH_TUI_LIVE_TOKEN.

use std::io::{Read, Write};
use std::net::TcpStream;

use hutch_tui::api_routines::{fetch_hooks, issue_hook_token, revoke_hook_token};
use hutch_tui::api_work::change_key;
use hutch_tui::channel::DaemonClient;

fn port() -> u16 {
    std::env::var("HUTCH_TUI_LIVE_PORT")
        .expect("HUTCH_TUI_LIVE_PORT")
        .parse()
        .expect("port")
}

fn client() -> DaemonClient {
    let token = std::env::var("HUTCH_TUI_LIVE_TOKEN").expect("HUTCH_TUI_LIVE_TOKEN");
    DaemonClient::new("127.0.0.1", port(), token)
}

/// One call to the inbound route, the way an outside sender makes it.
fn deliver(hook_token: &str, delivery: &str) -> u16 {
    let body = r#"{"event":"deploy finished"}"#;
    let request = format!(
        "POST /hooks/deploy HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Hutch-Hook-Token: {hook_token}\r\nIdempotency-Key: {delivery}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut stream = TcpStream::connect(("127.0.0.1", port())).expect("connect");
    stream.write_all(request.as_bytes()).expect("write");
    let mut answer = String::new();
    stream.read_to_string(&mut answer).expect("read");
    answer
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .expect("status")
}

fn token_set(client: &DaemonClient) -> bool {
    fetch_hooks(client)
        .expect("hooks")
        .into_iter()
        .find(|hook| hook.bot_id == "alpha" && hook.path == "/deploy")
        .expect("the /deploy trigger")
        .token_set
}

#[test]
#[ignore = "needs a running daemon: see the file comment"]
fn a_token_made_in_the_terminal_lets_a_call_in_and_removing_it_shuts_it_out() {
    let client = client();
    let key = change_key("hook-token", "alpha");
    let issued = issue_hook_token(&client, "alpha", "/deploy", &key).expect("issue");
    let token = issued["token"]
        .as_str()
        .expect("token shown once")
        .to_string();
    assert!(token_set(&client));
    let replay = issue_hook_token(&client, "alpha", "/deploy", &key).expect("replay");
    assert!(
        replay["token"].is_null(),
        "a replay never shows the token again"
    );
    assert_eq!(deliver(&token, &change_key("delivery", "one")), 202);
    let revoked = revoke_hook_token(&client, "alpha", "/deploy").expect("revoke");
    assert_eq!(revoked["revoked"], true, "{revoked}");
    assert!(!token_set(&client));
    assert_eq!(deliver(&token, &change_key("delivery", "two")), 401);
}
