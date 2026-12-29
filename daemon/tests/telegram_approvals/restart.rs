use super::*;

#[test]
fn restart_does_not_resend_a_prompt_and_reconciles_settled_requests() {
    let mut harness = Harness::new("tg-restart", 60);
    let run_id = create_run(harness.port);
    let approval = wait_pending(&harness, &run_id);
    let approval_id = approval
        .get("id")
        .and_then(Json::as_str)
        .expect("approval id")
        .to_string();
    let prompts = wait_prompts(&harness, 1);
    assert_eq!(prompts.len(), 1);
    harness.restart();
    let new_port = harness.port;
    let deadline = std::time::Instant::now() + TIMEOUT;
    while std::time::Instant::now() < deadline {
        if approval_state(new_port, &approval_id) != "pending" {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_ne!(
        approval_state(new_port, &approval_id),
        "pending",
        "restart left the request pending forever"
    );
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(
        harness.telegram.prompts().len(),
        1,
        "restart sent a duplicate approval prompt"
    );
    assert_eq!(records_of(&harness, &run_id, "tool.executed"), 0);
}
