//! Unit tests for browser control transitions and input validation.

use super::*;

#[test]
fn only_person_input_messages_are_forwarded() {
    let mouse = validate_input(
        &crate::json::parse(r#"{"type":"input_mouse","eventType":"mousePressed","x":12.5,"y":20,"button":"left","clickCount":1,"command":"close"}"#)
            .expect("json"),
    )
    .expect("mouse");
    assert_eq!(mouse.get("x").and_then(Json::as_f64), Some(12.5));
    assert!(mouse.get("command").is_none(), "unknown fields are dropped");
    let keys = validate_input(
        &crate::json::parse(
            r#"{"type":"input_keyboard","eventType":"keyDown","key":"a","code":"KeyA","text":"a"}"#,
        )
        .expect("json"),
    )
    .expect("keys");
    assert_eq!(keys.get("code").and_then(Json::as_str), Some("KeyA"));
    for bad in [
        r#"{"type":"config","maxFps":120}"#,
        r#"{"type":"command","action":"open"}"#,
        r#"{"type":"input_mouse","eventType":"bogus","x":1,"y":1}"#,
        r#"{"type":"input_mouse","eventType":"mousePressed","x":[1],"y":1}"#,
        r#"{"type":"input_insert_text","text":""}"#,
        r#"{"type":"input_keyboard","eventType":"char","text":"ok","key":"a\n"}"#,
    ] {
        assert!(
            validate_input(&crate::json::parse(bad).expect("json")).is_err(),
            "{bad} was accepted"
        );
    }
    let big = format!(
        r#"{{"type":"input_insert_text","text":"{}"}}"#,
        "x".repeat(5000)
    );
    assert!(validate_input(&crate::json::parse(&big).expect("json")).is_err());
}

fn wait_in_thread(
    control: &std::sync::Arc<Control>,
) -> std::sync::mpsc::Receiver<Result<(), WaitStop>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let control = std::sync::Arc::clone(control);
    std::thread::spawn(move || {
        let _ = tx.send(control.wait_agent(None, None));
    });
    rx
}

#[test]
fn a_waiting_call_wakes_on_resume_and_on_close() {
    let control = std::sync::Arc::new(Control::new("alpha"));
    control.set_state(State::Paused);
    let rx = wait_in_thread(&control);
    std::thread::sleep(Duration::from_millis(50));
    assert!(rx.try_recv().is_err());
    control.set_state(State::AgentControlled);
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)), Ok(Ok(())));

    control.set_state(State::TakeOver);
    let rx = wait_in_thread(&control);
    std::thread::sleep(Duration::from_millis(50));
    control.close();
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2)),
        Ok(Err(WaitStop::Closed))
    );
    assert!(!control.set_state(State::AgentControlled), "closed refuses");
}
