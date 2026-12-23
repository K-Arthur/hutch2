#[path = "support/mod.rs"]
mod support;

use hutch_daemon::json::Json;
use hutch_daemon::store::{RunStart, Store, TerminalRun, TerminalState};
use hutch_daemon::supervisor::paths;

use support::TestDir;

fn start(store: &Store, run_id: &str) {
    store
        .start_run(RunStart {
            run_id: run_id.to_string(),
            session_id: Some("session-1".to_string()),
            prompt: "streamed prompt".to_string(),
            bot_id: "bot".to_string(),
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

#[test]
fn streamed_chunks_persist_and_terminal_sync_survives_reopen() {
    let dir = TestDir::new("streamed");
    let path = paths::transcript_path(&dir.app_data());
    let store = Store::open(&path).expect("open");
    start(&store, "run-1");
    for index in 0..200 {
        store
            .append_unmapped(
                "run-1",
                "acp",
                "agent_message_chunk streaming delta",
                Json::object(vec![("text", Json::string(format!("tok{index} ")))]),
            )
            .expect("chunk");
    }
    let end = TerminalRun {
        run_id: "run-1".to_string(),
        state: TerminalState::Completed,
        detail: "done".to_string(),
        ended_at: "2026-12-11T00:00:03Z".to_string(),
    };
    assert!(store.end_run(&end).expect("end"));
    store.sync().expect("clean sync");
    drop(store);
    let reopened = Store::open(&path).expect("reopen");
    let records = reopened.records().expect("records");
    assert_eq!(records.len(), 1 + 200 + 2);
    assert_eq!(
        records
            .last()
            .and_then(|record| record.get("type"))
            .and_then(Json::as_str),
        Some("run.ended")
    );
    let detail = reopened.run("run-1").expect("detail").expect("run");
    assert!(detail.run.terminal);
    assert_eq!(detail.unmapped.len(), 201);
}
