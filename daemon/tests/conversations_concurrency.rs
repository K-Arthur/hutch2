#[path = "support/mod.rs"]
mod support;

#[path = "conversations_support/mod.rs"]
mod conversations_support;

use conversations_support::{Harness, text};
use hutch_daemon::json;

#[test]
fn concurrent_posts_with_one_idempotency_key_store_one_message() {
    let h = Harness::new("conv-concurrent-key");
    let id = h.create_dm("create-dm-concurrent");
    let port = h.port;
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
    let mut handles = Vec::new();
    for _ in 0..8 {
        let barrier = std::sync::Arc::clone(&barrier);
        let path = format!("/v1/conversations/{id}/messages");
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            conversations_support::raw_call(
                port,
                "POST",
                &path,
                "Idempotency-Key: concurrent-post-0001\r\n",
                r#"{"text":"once only"}"#,
            )
        }));
    }
    let mut ids = Vec::new();
    for handle in handles {
        let (status, body) = handle.join().expect("thread");
        assert_eq!(status, 202, "{body}");
        let value = json::parse(&body).expect("json");
        ids.push(text(&value, "message_id"));
    }
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 1, "{ids:?}");
    let messages = h.wait_replies(&id, 1);
    let users = messages.iter().filter(|(who, _)| who == "user").count();
    assert_eq!(users, 1, "{messages:?}");
}
