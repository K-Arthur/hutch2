//! A transcript cut off mid-record is crash damage and must not open.
//!
//! `Store::open` waits briefly for an append that is still in flight (see
//! `daemon/src/store/settle.rs`). This proves that wait does not turn a tail
//! that never completes into a success.

#[path = "support/mod.rs"]
mod support;

use hutch_daemon::store::{RunStart, Store, StoreError};
use hutch_daemon::supervisor::paths;

use support::TestDir;

#[test]
fn a_transcript_cut_off_mid_record_still_refuses_to_open() {
    let dir = TestDir::new("cut-off-tail");
    let path = paths::transcript_path(&dir.app_data());
    {
        let store = Store::open(&path).expect("open store");
        store
            .start_run(RunStart {
                run_id: "run-1".to_string(),
                session_id: Some("session-1".to_string()),
                prompt: "test prompt".to_string(),
                bot_id: "default".to_string(),
                backend: "zeroclaw".to_string(),
                provider: "provider".to_string(),
                model: "model".to_string(),
                routing_chain: vec![],
                routing_index: 0,
                turn: 1,
                occurred_at: "2026-12-11T00:00:00Z".to_string(),
            })
            .expect("start run");
    }
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .expect("append");
    std::io::Write::write_all(&mut file, b"{\"schema_version\":\"1.4.0\",\"seq\"").expect("cut");
    match Store::open(&path) {
        Err(StoreError::Invalid(message)) => {
            assert!(message.contains("partial record"), "{message}");
        }
        Err(other) => panic!("wrong error for a cut-off tail: {other:?}"),
        Ok(_) => panic!("a transcript with a cut-off tail must not open"),
    }
}
