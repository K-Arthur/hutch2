use super::*;
use serde_json::json;

fn chunk(seq: u64, text: &str) -> Value {
    json!({
        "record_kind": "unmapped",
        "run_seq": seq,
        "occurred_at": "2026-12-15T12:00:01.000Z",
        "raw": { "params": { "update": {
            "sessionUpdate": "agent_message_chunk",
            "content": { "text": text }
        }}}
    })
}

#[test]
fn streams_chunks_at_arbitrary_boundaries_into_one_message() {
    let records = vec![chunk(1, "Hel"), chunk(2, "lo wor"), chunk(3, "ld")];
    let items = build_timeline(
        "hi",
        &records,
        &[],
        "running",
        None,
        "2026-12-15T12:00:00.000Z",
    );
    assert_eq!(items.len(), 2);
    match &items[1].kind {
        ItemKind::Assistant(text) => assert_eq!(text, "Hello world"),
        _ => panic!("expected assistant"),
    }
}

#[test]
fn tool_cards_follow_receipt_and_approval_state() {
    type Tool = ToolCallJoin;
    let records = vec![
        json!({
            "type": "tool.proposed",
            "run_seq": 1,
            "occurred_at": "2026-12-15T12:00:02.000Z",
            "payload": {"tool_call_id": "t1", "tool_name": "file.read", "raw_input": {"path": "a.txt"}}
        }),
        json!({
            "type": "tool.executed",
            "run_seq": 2,
            "payload": {
                "tool_call_id": "t1",
                "result": {"output": "ok"},
                "receipt": {"tool_call_id": "t1", "kind": "execution", "outcome": "executed", "output": "ok"}
            }
        }),
    ];
    let items = build_timeline("hi", &records, &[Tool::default()], "running", None, "");
    let tool = items
        .iter()
        .find_map(|item| match &item.kind {
            ItemKind::Tool(tool) => Some(tool),
            _ => None,
        })
        .expect("tool");
    assert_eq!(tool.status, ToolState::Done);
    assert_eq!(tool.output, "ok");
}

#[test]
fn ended_content_is_authoritative_and_cancelled_is_terminal() {
    let records = vec![
        chunk(1, "partial"),
        json!({
            "type": "run.ended",
            "run_seq": 2,
            "payload": {"content": "partial reply", "content_matches": false}
        }),
    ];
    let items = build_timeline(
        "hi",
        &records,
        &[],
        "cancelled",
        None,
        "2026-12-15T12:00:00.000Z",
    );
    assert!(is_terminal_state("cancelled"));
    match &items[1].kind {
        ItemKind::Assistant(text) => assert_eq!(text, "partial"),
        _ => panic!("expected assistant"),
    }
    assert!(matches!(
        items[2].kind,
        ItemKind::System(SystemKind::ContentMismatch)
    ));
}
