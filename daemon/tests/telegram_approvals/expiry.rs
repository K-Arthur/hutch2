use super::*;

#[test]
fn expired_request_updates_its_prompt_and_fails_closed() {
    let harness = Harness::new("tg-expire", 30);
    let run_id = create_run(harness.port);
    let approval = wait_pending(&harness, &run_id);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let prompts = wait_prompts(&harness, 1);
    let approve_data = buttons(&prompts[0])[0].1.clone();
    let message_id = prompts[0]
        .get("message_id")
        .and_then(Json::as_i64)
        .expect("message id");
    assert!(wait_until(Duration::from_secs(35), || {
        approval_state(harness.port, &approval_id) == "expired"
    }));
    let _ = wait_edit_text(
        &harness,
        "Expired before a decision",
        Duration::from_secs(5),
    );
    harness.telegram.push_callback(
        PAIRED_USER,
        PAIRED_CHAT,
        message_id,
        &approve_data,
        "private",
    );
    let answers = wait_answer(&harness, 1);
    assert!(
        answers[0]
            .get("text")
            .and_then(Json::as_str)
            .is_some_and(|text| text.contains("Expired"))
    );
    assert_eq!(records_of(&harness, &run_id, "tool.executed"), 0);
}
