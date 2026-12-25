#[path = "support/mod.rs"]
mod support;

#[path = "studio_support/mod.rs"]
mod studio;

use hutch_daemon::json::Json;
use studio::{
    Harness, action, add_vertical_short, create_plan, field_str, find_item, item_id, plan_id,
    post_json, read_plan,
};

fn ledger_entries(harness: &Harness) -> usize {
    let path = harness.app_data.join("studio").join("publish-ledger.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return 0;
    };
    let Ok(value) = hutch_daemon::json::parse(&text) else {
        return 0;
    };
    value.as_object().map(<[(String, Json)]>::len).unwrap_or(0)
}

fn schedule_unapproved(harness: &Harness, plan: &str, item: &str, slot: &str, zone: &str) {
    let (status, submitted) = action(harness.port, plan, item, "submit", &Json::object(vec![]));
    assert_eq!(status, 200, "submit: {submitted}");
    let body = Json::object(vec![
        ("scheduled_for", Json::string(slot)),
        ("timezone", Json::string(zone)),
    ]);
    let (status, scheduled) = action(harness.port, plan, item, "schedule", &body);
    assert_eq!(status, 200, "schedule: {scheduled}");
}

fn add_scheduled_unapproved(harness: &Harness, plan: &str, title: &str, slot: &str) -> String {
    let item = add_vertical_short(harness, plan, title, Some(slot));
    let iid = item_id(&item);
    schedule_unapproved(harness, plan, &iid, slot, "America/Los_Angeles");
    iid
}

fn state_of(harness: &Harness, plan: &str, item: &str) -> String {
    field_str(find_item(&read_plan(harness, plan), item), "state").to_string()
}

fn create_local_cap_plan(harness: &Harness) -> String {
    let body = Json::object(vec![
        (
            "campaign",
            Json::object(vec![("name", Json::string("Local cap"))]),
        ),
        (
            "auto_publish",
            Json::object(vec![
                ("enabled", Json::from(true)),
                (
                    "platforms",
                    Json::Array(vec![Json::string("youtube_short")]),
                ),
                ("max_per_day", Json::from(1u64)),
            ]),
        ),
    ]);
    let (status, plan) = post_json(harness.port, "/v1/studio/plans", &body);
    assert_eq!(status, 201, "{plan}");
    plan_id(&plan)
}

#[test]
fn auto_publish_daily_cap_resets_at_local_midnight_not_utc() {
    let harness = Harness::new("studio-local-day-cap");
    let id = create_local_cap_plan(&harness);
    let first = add_scheduled_unapproved(&harness, &id, "Late local", "2026-12-28T07:30:00Z");
    harness.tick("2026-12-28T07:30:05Z");
    assert_eq!(state_of(&harness, &id, &first), "published");
    let second = add_scheduled_unapproved(
        &harness,
        &id,
        "After local midnight",
        "2026-12-28T08:30:00Z",
    );
    harness.tick("2026-12-28T08:30:05Z");
    assert_eq!(
        state_of(&harness, &id, &second),
        "published",
        "local Dec 28 is a new day even though both posts are Dec 28 UTC"
    );
    let third = add_scheduled_unapproved(&harness, &id, "Same local day", "2026-12-28T09:00:00Z");
    harness.tick("2026-12-28T09:00:05Z");
    assert_eq!(
        state_of(&harness, &id, &third),
        "missed",
        "the local-day cap already used its one auto-publish"
    );
}

#[test]
fn fall_back_slot_publishes_once_and_does_not_repeat() {
    let harness = Harness::new("studio-dst-fallback");
    let plan = create_plan(harness.port, "DST", "prompt", 900);
    let id = plan_id(&plan);
    let item = add_vertical_short(&harness, &id, "Fall back", Some("2026-11-01T08:30:00Z"));
    let iid = item_id(&item);
    schedule_unapproved(
        &harness,
        &id,
        &iid,
        "2026-11-01T08:30:00Z",
        "America/Los_Angeles",
    );
    let (status, approved) = action(
        harness.port,
        &id,
        &iid,
        "approve",
        &Json::object(vec![
            ("approved", Json::from(true)),
            ("decided_by", Json::string("tester")),
        ]),
    );
    assert_eq!(status, 200, "{approved}");
    harness.tick("2026-11-01T08:30:01Z");
    let first = read_plan(&harness, &id);
    assert_eq!(field_str(find_item(&first, &iid), "state"), "published");
    harness.tick("2026-11-01T09:30:01Z");
    let later = read_plan(&harness, &id);
    let item = find_item(&later, &iid);
    assert_eq!(field_str(item, "state"), "published");
    assert_eq!(
        item.get("provider")
            .and_then(|p| p.get("attempts"))
            .and_then(Json::as_u64),
        Some(1)
    );
    assert_eq!(ledger_entries(&harness), 1);
}
