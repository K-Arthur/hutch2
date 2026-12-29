use super::*;

fn deny_flow(harness: &Harness) {
    let run_id = create_run(harness.port);
    let approval = wait_pending(harness, &run_id);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let prompts = wait_prompts(harness, 1);
    let message_id = prompts[0]
        .get("message_id")
        .and_then(Json::as_i64)
        .expect("message id");
    let deny_data = buttons(&prompts[0])[1].1.clone();
    harness
        .telegram
        .push_callback(PAIRED_USER, PAIRED_CHAT, message_id, &deny_data, "private");
    assert!(wait_until(TIMEOUT, || {
        approval_state(harness.port, &approval_id) == "denied"
    }));
    assert!(wait_until(TIMEOUT, || {
        run_state(harness.port, &run_id) == "completed"
    }));
    assert_eq!(records_of(harness, &run_id, "tool.executed"), 0);
    let _ = wait_edit_text(harness, "Denied on Telegram", TIMEOUT);
}

fn cancel_flow(harness: &Harness) {
    let cancel_run = create_run(harness.port);
    let cancel_approval = wait_pending(harness, &cancel_run);
    let cancel_id = cancel_approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let prompts = wait_prompts(harness, 2);
    let cancel_prompt = &prompts[1];
    let cancel_message = cancel_prompt
        .get("message_id")
        .and_then(Json::as_i64)
        .expect("message id");
    let cancel_data = buttons(cancel_prompt)[0].1.clone();
    let (status, body) = api(
        harness.port,
        "POST",
        &format!("/v1/runs/{cancel_run}/cancel"),
        "",
    );
    assert!(matches!(status, 200 | 202), "{status}: {body}");
    assert!(wait_until(TIMEOUT, || {
        approval_state(harness.port, &cancel_id) == "withdrawn"
    }));
    let _ = wait_edit_text(harness, "Withdrawn", TIMEOUT);
    assert_eq!(records_of(harness, &cancel_run, "tool.executed"), 0);
    harness.telegram.push_callback(
        PAIRED_USER,
        PAIRED_CHAT,
        cancel_message,
        &cancel_data,
        "private",
    );
    let answers = wait_answer(harness, 2);
    assert!(
        answers[1]
            .get("text")
            .and_then(Json::as_str)
            .is_some_and(|text| text.contains("Withdrawn"))
    );
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(records_of(harness, &cancel_run, "tool.executed"), 0);
}

#[test]
fn deny_and_cancel_resolve_and_never_execute() {
    let harness = Harness::new("tg-deny-cancel", 60);
    deny_flow(&harness);
    cancel_flow(&harness);
}
