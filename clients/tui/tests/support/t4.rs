use serde_json::json;

use hutch_tui::model::RunSummary;
use hutch_tui::work::approval::ApprovalView;
use hutch_tui::work::private::PrivateModelView;

use super::{approval, run_summary};

pub fn cloud_model() -> PrivateModelView {
    PrivateModelView {
        model: "proof-model".into(),
        provider: "proofcloud".into(),
        provider_name: "Proof Cloud".into(),
        provider_kind: "other".into(),
        local: false,
        fully_private: false,
        warning: Some(
            "This private chat sends your messages to Proof Cloud. Hutch saves nothing, reads no memory and syncs nothing, but Proof Cloud sees the conversation."
                .into(),
        ),
        local_option: "A model on this computer is the only fully private option.".into(),
    }
}

pub fn private_approval(run_id: &str, options: &[&str]) -> ApprovalView {
    approval(
        "private-approval-1",
        run_id,
        "write",
        "write_file",
        "secret-notes.txt",
        options,
        "2099-12-31T00:00:00.000Z",
        "pd-private-1",
    )
}

pub fn chunk_record(seq: u64, text: &str) -> serde_json::Value {
    json!({
        "schema_version": "1.2.0",
        "store_seq": seq,
        "run_id": "private-100-77",
        "run_seq": seq,
        "record_kind": "unmapped",
        "source": "acp",
        "reason": "private live event; never stored",
        "raw": {
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": "sess-private",
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": text}
                }
            }
        },
        "mapped": false
    })
}

pub fn private_run_summary(id: &str, state: &str, terminal: bool, prompt: &str) -> RunSummary {
    let mut run = run_summary(id, state, terminal, prompt);
    run.private = true;
    run.session_id = Some("sess-private".into());
    run
}
