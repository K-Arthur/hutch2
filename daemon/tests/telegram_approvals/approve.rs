use super::*;

struct Prompt {
    message_id: i64,
    approve: String,
    deny: String,
}

fn inspect_prompt(harness: &Harness, approval_id: &str) -> Prompt {
    let prompts = wait_prompts(harness, 1);
    let prompt = &prompts[0];
    let message_id = prompt
        .get("message_id")
        .and_then(Json::as_i64)
        .expect("message id");
    let text = prompt.get("text").and_then(Json::as_str).unwrap_or("");
    assert!(text.contains("Waiting on you"), "{text}");
    assert!(text.contains("One-time decision only"), "{text}");
    assert!(text.contains("Medium risk"), "{text}");
    assert!(text.contains("API_KEY=[hidden]"), "{text}");
    assert!(
        !text.contains("supersecret123"),
        "secret leaked into prompt: {text}"
    );
    let offered = buttons(prompt);
    assert_eq!(
        offered
            .iter()
            .map(|(label, _)| label.as_str())
            .collect::<Vec<_>>(),
        vec!["Approve once", "Deny"]
    );
    assert!(offered[0].1.len() <= 64, "{}", offered[0].1);
    assert!(
        !offered[0].1.contains(approval_id),
        "raw approval id in callback data"
    );
    assert!(!offered[0].1.contains("notes.txt"));
    Prompt {
        message_id,
        approve: offered[0].1.clone(),
        deny: offered[1].1.clone(),
    }
}

fn assert_forged_callbacks_refused(harness: &Harness, approval_id: &str, prompt: &Prompt) {
    harness.telegram.push_callback(
        222222,
        PAIRED_CHAT,
        prompt.message_id,
        &prompt.approve,
        "private",
    );
    let answers = wait_answer(harness, 1);
    assert_eq!(
        answers[0].get("text").and_then(Json::as_str),
        Some("Not allowed.")
    );
    harness.telegram.push_callback(
        PAIRED_USER,
        6001,
        prompt.message_id,
        &prompt.approve,
        "private",
    );
    let answers = wait_answer(harness, 2);
    assert_eq!(
        answers[1].get("text").and_then(Json::as_str),
        Some("Not allowed.")
    );
    harness.telegram.push_callback(
        PAIRED_USER,
        PAIRED_CHAT,
        prompt.message_id,
        &prompt.approve,
        "group",
    );
    let answers = wait_answer(harness, 3);
    assert_eq!(
        answers[2].get("text").and_then(Json::as_str),
        Some("Not allowed.")
    );
    harness
        .telegram
        .push_callback(PAIRED_USER, PAIRED_CHAT, 999999, &prompt.approve, "private");
    let answers = wait_answer(harness, 4);
    assert_eq!(
        answers[3].get("text").and_then(Json::as_str),
        Some("This request is no longer available.")
    );
    let token = prompt.approve.split(':').nth(1).expect("callback token");
    harness.telegram.push_callback(
        PAIRED_USER,
        PAIRED_CHAT,
        prompt.message_id,
        &format!("approval:{token}:always"),
        "private",
    );
    let answers = wait_answer(harness, 5);
    assert_eq!(
        answers[4].get("text").and_then(Json::as_str),
        Some("Unknown action.")
    );
    assert_eq!(approval_state(harness.port, approval_id), "pending");
}

fn assert_approved_once(harness: &Harness, run_id: &str, approval_id: &str, prompt: &Prompt) {
    harness.telegram.push_callback(
        PAIRED_USER,
        PAIRED_CHAT,
        prompt.message_id,
        &prompt.approve,
        "private",
    );
    assert!(wait_until(TIMEOUT, || {
        approval_state(harness.port, approval_id) == "approved"
    }));
    assert!(wait_until(TIMEOUT, || {
        run_state(harness.port, run_id) == "completed"
    }));
    let answers = wait_answer(harness, 6);
    assert!(
        answers[5]
            .get("text")
            .and_then(Json::as_str)
            .is_some_and(|text| text.contains("Approved once"))
    );
    let edit = wait_edit_text(harness, "Approved once", TIMEOUT);
    assert_eq!(
        edit.get("reply_markup")
            .and_then(|markup| markup.get("inline_keyboard"))
            .and_then(Json::as_array)
            .map(|items| items.len()),
        Some(0)
    );
    let records = harness.open_store().records().expect("records");
    let decided: Vec<&Json> = records
        .iter()
        .filter(|record| {
            record.get("type").and_then(Json::as_str) == Some("approval.decided")
                && record
                    .get("payload")
                    .and_then(|payload| payload.get("approval_id"))
                    .and_then(Json::as_str)
                    == Some(approval_id)
        })
        .collect();
    assert_eq!(decided.len(), 1);
    assert_eq!(
        decided[0]
            .get("payload")
            .and_then(|payload| payload.get("decided_by"))
            .and_then(Json::as_str),
        Some("telegram")
    );
    assert_eq!(
        decided[0]
            .get("payload")
            .and_then(|payload| payload.get("decision"))
            .and_then(Json::as_str),
        Some("approve_once")
    );
    assert_eq!(records_of(harness, run_id, "tool.executed"), 1);
}

fn assert_replay_rejected(harness: &Harness, run_id: &str, prompt: &Prompt) {
    let prompts_before = harness.telegram.prompts().len();
    harness.telegram.push_callback(
        PAIRED_USER,
        PAIRED_CHAT,
        prompt.message_id,
        &prompt.approve,
        "private",
    );
    let answers = wait_answer(harness, 7);
    assert!(
        answers[6]
            .get("text")
            .and_then(Json::as_str)
            .is_some_and(|text| text.contains("Already approved"))
    );
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(records_of(harness, run_id, "tool.executed"), 1);
    assert_eq!(harness.telegram.prompts().len(), prompts_before);
}

#[test]
fn inline_approval_round_trip_rejects_forgeries_and_duplicate_callbacks() {
    let harness = Harness::new("tg-approve", 60);
    let run_id = create_run(harness.port);
    let approval = wait_pending(&harness, &run_id);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let prompt = inspect_prompt(&harness, &approval_id);
    assert_forged_callbacks_refused(&harness, &approval_id, &prompt);
    assert_approved_once(&harness, &run_id, &approval_id, &prompt);
    assert_replay_rejected(&harness, &run_id, &prompt);
    assert!(!prompt.deny.is_empty());
}
