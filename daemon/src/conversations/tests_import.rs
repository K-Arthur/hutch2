use crate::store::RunStart;

use super::ImportChat;
use super::ops::CreateRequest;
use super::tests::{Setup, end, messages, setup};

fn start_import_run(setup: &Setup, run_id: &str, prompt: &str, reply: &str) {
    setup
        .store
        .start_run(RunStart {
            run_id: run_id.to_string(),
            session_id: Some("sess-1".to_string()),
            prompt: prompt.to_string(),
            bot_id: "default".to_string(),
            backend: "zeroclaw".to_string(),
            provider: "p".to_string(),
            model: "m".to_string(),
            routing_chain: Vec::new(),
            routing_index: 0,
            turn: 1,
            occurred_at: crate::time::now_rfc3339(),
        })
        .expect("start run");
    end(&setup.store, run_id, reply);
}

#[test]
fn an_import_retry_completes_a_partial_conversation() {
    let setup = setup("import-retry");
    start_import_run(&setup, "run-import-1", "first question", "first answer");
    start_import_run(&setup, "run-import-2", "second question", "second answer");
    let id = setup
        .conversations
        .create(CreateRequest {
            kind: "dm".to_string(),
            agent_id: "default".to_string(),
            title: Some("Old chat".to_string()),
            key: Some("import:desktop:local-1".to_string()),
            peer: None,
            members: Vec::new(),
            mention_rule: None,
        })
        .expect("existing conversation")
        .id;
    let chats = vec![ImportChat {
        id: "local-1".to_string(),
        title: "Old chat".to_string(),
        agent_id: "default".to_string(),
        run_ids: vec!["run-import-1".to_string(), "run-import-2".to_string()],
    }];
    let report = setup
        .conversations
        .import("desktop", &chats)
        .expect("import retry");
    assert_eq!(report.imported.len(), 1, "{report:?}");
    assert_eq!(
        messages(&setup, &id),
        vec![
            ("user".to_string(), "first question".to_string()),
            ("agent".to_string(), "first answer".to_string()),
            ("user".to_string(), "second question".to_string()),
            ("agent".to_string(), "second answer".to_string()),
        ]
    );
    let again = setup
        .conversations
        .import("desktop", &chats)
        .expect("import again");
    assert_eq!(again.already.len(), 1, "{again:?}");
    assert_eq!(messages(&setup, &id).len(), 4);
}
