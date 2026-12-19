use super::*;
use serde_json::json;

#[test]
fn run_list_origin_classifies_schedule_trigger_and_channel_tasks() {
    let bots = BTreeMap::new();
    let schedule = json!({
        "id": "run-1",
        "bot_id": "alpha",
        "prompt": "SCHEDULED_TASK review",
        "origin": { "ref": "schedule:alpha" }
    });
    let fields = records::task_fields_from_run(&schedule, &bots).expect("schedule task");
    assert_eq!(fields.id, "task-schedule-alpha");
    assert_eq!(fields.origin, "schedule");

    let trigger = json!({
        "id": "run-2",
        "bot_id": "alpha",
        "prompt": "watched file",
        "origin": { "ref": "trigger:alpha:0" }
    });
    let fields = records::task_fields_from_run(&trigger, &bots).expect("trigger task");
    assert_eq!(fields.id, "task-trigger-alpha-0");
    assert_eq!(fields.bot_id, "alpha");

    let channel = json!({
        "id": "run-3",
        "bot_id": "alpha",
        "prompt": "Telegram message",
        "origin": { "ref": "channel:telegram", "channel": "telegram", "job_chat_id": "job-1" }
    });
    let fields = records::task_fields_from_run(&channel, &bots).expect("channel task");
    assert_eq!(fields.id, "job-1");
    assert_eq!(fields.channel, "telegram");
    assert_eq!(fields.message, "Telegram message");
}

#[test]
fn ordinary_chat_runs_are_not_tasks() {
    let bots = BTreeMap::new();
    let chat = json!({
        "id": "run-1",
        "bot_id": "default",
        "prompt": "hello",
        "origin": { "ref": "supervisor" }
    });
    assert!(records::task_fields_from_run(&chat, &bots).is_none());
    let none = json!({ "id": "run-2", "bot_id": "default", "prompt": "hello", "origin": null });
    assert!(records::task_fields_from_run(&none, &bots).is_none());
}

#[test]
fn task_state_and_cost_use_run_list_summaries() {
    let old =
        json!({ "id": "r1", "state": "completed", "cost": { "known": true, "amount_usd": 0.25 } });
    let waiting = json!({ "id": "r2", "state": "waiting_approval", "cost": { "known": true, "amount_usd": 0.5 } });
    let refs = [&old, &waiting];
    assert_eq!(records::task_state_runs(&refs).0, "needs-you");
    assert_eq!(records::task_cost_runs(&refs), "$0.75");
    let unknown = json!({ "id": "r3", "state": "completed", "cost": { "known": false } });
    assert_eq!(records::task_cost_runs(&[&unknown]), "");
}
