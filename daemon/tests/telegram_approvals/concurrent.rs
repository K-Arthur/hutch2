use super::*;

#[test]
fn concurrent_requests_remain_independent_in_one_private_chat() {
    let harness = Harness::with_agents("tg-concurrent", 60, &["a", "b"]);
    let run_a = create_run_for(harness.port, "a");
    let run_b = create_run_for(harness.port, "b");
    let approval_a = wait_pending(&harness, &run_a);
    let approval_b = wait_pending(&harness, &run_b);
    let approval_a = approval_a
        .get("id")
        .and_then(Json::as_str)
        .expect("id a")
        .to_string();
    let approval_b = approval_b
        .get("id")
        .and_then(Json::as_str)
        .expect("id b")
        .to_string();
    let prompts = wait_prompts(&harness, 2);
    let message_a = prompts[0]
        .get("message_id")
        .and_then(Json::as_i64)
        .expect("message a");
    let message_b = prompts[1]
        .get("message_id")
        .and_then(Json::as_i64)
        .expect("message b");
    let approve_a = buttons(&prompts[0])[0].1.clone();
    let deny_b = buttons(&prompts[1])[1].1.clone();
    harness
        .telegram
        .push_callback(PAIRED_USER, PAIRED_CHAT, message_a, &approve_a, "private");
    assert!(wait_until(TIMEOUT, || {
        approval_state(harness.port, &approval_a) == "approved"
    }));
    assert_eq!(approval_state(harness.port, &approval_b), "pending");
    assert_eq!(records_of(&harness, &run_a, "tool.executed"), 1);
    assert_eq!(records_of(&harness, &run_b, "tool.executed"), 0);
    harness
        .telegram
        .push_callback(PAIRED_USER, PAIRED_CHAT, message_b, &deny_b, "private");
    assert!(wait_until(TIMEOUT, || {
        approval_state(harness.port, &approval_b) == "denied"
    }));
    assert!(wait_until(TIMEOUT, || {
        run_state(harness.port, &run_a) == "completed"
            && run_state(harness.port, &run_b) == "completed"
    }));
    assert_eq!(records_of(&harness, &run_a, "tool.executed"), 1);
    assert_eq!(records_of(&harness, &run_b, "tool.executed"), 0);
}
