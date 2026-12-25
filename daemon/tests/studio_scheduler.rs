#[path = "support/mod.rs"]
mod support;

#[path = "studio_support/mod.rs"]
mod studio;

use hutch_daemon::json::Json;
use studio::{
    Harness, action, add_vertical_short, create_plan, field_str, find_item, get_json, item_id,
    plan_id, post_json, publish_ready, read_plan, set_item_field, set_provider_field, write_plan,
};

fn assert_dryrun_published(harness: &Harness, plan_id: &str, item_id: &str) {
    let plan = read_plan(harness, plan_id);
    let item = find_item(&plan, item_id);
    assert_eq!(field_str(item, "state"), "published");
    let publish_id = item
        .get("provider")
        .and_then(|p| p.get("publish_id"))
        .and_then(Json::as_str)
        .unwrap_or("");
    assert!(publish_id.starts_with("dryrun-"), "{publish_id}");
}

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

#[test]
fn unapproved_due_post_is_blocked_and_marked_missed() {
    let harness = Harness::new("studio-gate");
    let plan = create_plan(harness.port, "Gate", "prompt", 900);
    let id = plan_id(&plan);
    let item = add_vertical_short(
        &harness,
        &id,
        "Needs approval",
        Some("2026-12-28T17:00:00Z"),
    );
    let iid = item_id(&item);
    let (status, _) = action(harness.port, &id, &iid, "submit", &Json::object(vec![]));
    assert_eq!(status, 200);
    let (status, scheduled) = action(
        harness.port,
        &id,
        &iid,
        "schedule",
        &Json::object(vec![(
            "scheduled_for",
            Json::string("2026-12-28T17:00:00Z"),
        )]),
    );
    assert_eq!(status, 200, "{scheduled}");
    let (status, blocked) = action(harness.port, &id, &iid, "publish", &Json::object(vec![]));
    assert_eq!(status, 409, "{blocked}");
    assert_eq!(field_str(&blocked, "code"), "publish_not_approved");
    let report = harness.tick("2026-12-28T17:00:10Z");
    let events = report
        .get("events")
        .and_then(Json::as_array)
        .expect("events");
    assert!(
        events
            .iter()
            .any(|e| field_str(e, "item_id") == iid && field_str(e, "status") == "missed"),
        "{report}"
    );
    let plan = read_plan(&harness, &id);
    let item = find_item(&plan, &iid);
    assert_eq!(field_str(item, "state"), "missed");
    assert_eq!(
        item.get("provider")
            .and_then(|p| p.get("needs_confirmation"))
            .and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(ledger_entries(&harness), 0);
}

#[test]
fn missed_post_recovers_after_reschedule_and_approval() {
    let harness = Harness::new("studio-missed");
    let plan = create_plan(harness.port, "Recover", "prompt", 900);
    let id = plan_id(&plan);
    let item = add_vertical_short(&harness, &id, "Missed cut", Some("2026-12-28T17:00:00Z"));
    let iid = item_id(&item);
    publish_ready(&harness, &id, &iid, "2026-12-28T17:00:00Z");
    harness.tick("2026-12-28T18:00:00Z");
    let plan = read_plan(&harness, &id);
    let item = find_item(&plan, &iid);
    assert_eq!(
        field_str(item, "state"),
        "missed",
        "stale post must not publish"
    );
    assert_eq!(
        item.get("provider")
            .and_then(|p| p.get("last_error"))
            .and_then(|e| e.get("code"))
            .and_then(Json::as_str),
        Some("missed_schedule")
    );
    let (status, rescheduled) = action(
        harness.port,
        &id,
        &iid,
        "reschedule",
        &Json::object(vec![(
            "scheduled_for",
            Json::string("2026-12-29T17:00:00Z"),
        )]),
    );
    assert_eq!(status, 200, "{rescheduled}");
    assert_eq!(field_str(&rescheduled, "state"), "scheduled");
    assert_eq!(
        rescheduled
            .get("approval")
            .and_then(|a| a.get("state"))
            .and_then(Json::as_str),
        Some("pending")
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
    harness.tick("2026-12-29T17:00:02Z");
    assert_dryrun_published(&harness, &id, &iid);
}

#[test]
fn grace_window_publishes_within_grace_and_never_beyond() {
    let harness = Harness::new("studio-grace");
    let plan = create_plan(harness.port, "Grace", "grace_window", 900);
    let id = plan_id(&plan);
    let first = add_vertical_short(&harness, &id, "Within grace", Some("2026-12-28T17:00:00Z"));
    let first_id = item_id(&first);
    publish_ready(&harness, &id, &first_id, "2026-12-28T17:00:00Z");
    harness.tick("2026-12-28T17:10:00Z");
    assert_eq!(
        field_str(find_item(&read_plan(&harness, &id), &first_id), "state"),
        "published"
    );

    let second_plan = create_plan(harness.port, "Grace late", "grace_window", 300);
    let second_id = plan_id(&second_plan);
    let second = add_vertical_short(
        &harness,
        &second_id,
        "Outside grace",
        Some("2026-12-28T16:00:00Z"),
    );
    let second_item = item_id(&second);
    publish_ready(&harness, &second_id, &second_item, "2026-12-28T16:00:00Z");
    harness.tick("2026-12-28T17:00:00Z");
    let plan = read_plan(&harness, &second_id);
    assert_eq!(field_str(find_item(&plan, &second_item), "state"), "missed");
}

#[test]
fn due_approved_post_publishes_once_and_replays_idempotently() {
    let harness = Harness::new("studio-idempotent");
    let plan = create_plan(harness.port, "Idempotent", "prompt", 900);
    let id = plan_id(&plan);
    let item = add_vertical_short(&harness, &id, "Exactly once", Some("2026-12-28T17:00:00Z"));
    let iid = item_id(&item);
    publish_ready(&harness, &id, &iid, "2026-12-28T17:00:00Z");
    harness.tick("2026-12-28T17:00:01Z");
    let plan = read_plan(&harness, &id);
    let item = find_item(&plan, &iid);
    assert_eq!(field_str(item, "state"), "published");
    let publish_id = item
        .get("provider")
        .and_then(|p| p.get("publish_id"))
        .and_then(Json::as_str)
        .expect("publish id")
        .to_string();
    let attempts = item
        .get("provider")
        .and_then(|p| p.get("attempts"))
        .and_then(Json::as_u64);
    assert_eq!(attempts, Some(1));
    assert_eq!(ledger_entries(&harness), 1);
    harness.tick("2026-12-28T17:05:00Z");
    let (status, replay) = action(harness.port, &id, &iid, "publish", &Json::object(vec![]));
    assert_eq!(status, 200, "{replay}");
    assert_eq!(
        replay.get("idempotent_replay").and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(
        replay
            .get("provider")
            .and_then(|p| p.get("publish_id"))
            .and_then(Json::as_str),
        Some(publish_id.as_str())
    );
    assert_eq!(
        replay
            .get("provider")
            .and_then(|p| p.get("attempts"))
            .and_then(Json::as_u64),
        Some(1)
    );
    assert_eq!(ledger_entries(&harness), 1);
}

#[test]
fn failed_retryable_post_waits_for_backoff_then_retries() {
    let harness = Harness::new("studio-retry");
    let plan = create_plan(harness.port, "Retry", "prompt", 900);
    let id = plan_id(&plan);
    let item = add_vertical_short(&harness, &id, "Retry cut", Some("2026-12-28T17:00:00Z"));
    let iid = item_id(&item);
    publish_ready(&harness, &id, &iid, "2026-12-28T17:00:00Z");
    let mut plan = read_plan(&harness, &id);
    set_item_field(&mut plan, &iid, "state", Json::string("failed"));
    let error = Json::object(vec![
        ("code", Json::string("rate_limited")),
        ("kind", Json::string("rate_limited")),
        ("message", Json::string("slow down")),
        ("retryable", Json::from(true)),
    ]);
    set_provider_field(&mut plan, &iid, "last_error", error);
    set_provider_field(
        &mut plan,
        &iid,
        "next_attempt_at",
        Json::string("2026-12-28T17:01:00Z"),
    );
    write_plan(&harness, &plan);
    harness.tick("2026-12-28T17:00:30Z");
    assert_eq!(
        field_str(find_item(&read_plan(&harness, &id), &iid), "state"),
        "failed"
    );
    harness.tick("2026-12-28T17:01:05Z");
    let plan = read_plan(&harness, &id);
    let item = find_item(&plan, &iid);
    assert_eq!(field_str(item, "state"), "published", "{item}");
    assert_eq!(
        item.get("provider").and_then(|p| p.get("last_error")),
        Some(&Json::Null)
    );
}

#[test]
fn publishing_crash_reconciles_from_ledger_without_duplicate() {
    let harness = Harness::new("studio-reconcile");
    let plan = create_plan(harness.port, "Reconcile", "prompt", 900);
    let id = plan_id(&plan);
    let item = add_vertical_short(&harness, &id, "Crash cut", Some("2026-12-28T17:00:00Z"));
    let iid = item_id(&item);
    publish_ready(&harness, &id, &iid, "2026-12-28T17:00:00Z");
    let mut plan = read_plan(&harness, &id);
    let key = format!("st:test-{}", "a".repeat(32));
    set_item_field(&mut plan, &iid, "state", Json::string("publishing"));
    set_provider_field(&mut plan, &iid, "idempotency_key", Json::string(&key));
    set_provider_field(&mut plan, &iid, "attempts", Json::from(1u64));
    set_provider_field(
        &mut plan,
        &iid,
        "last_attempt_at",
        Json::string("2026-12-28T16:59:55Z"),
    );
    let plan_id_value = field_str(&plan, "plan_id").to_string();
    write_plan(&harness, &plan);
    let receipt = Json::object(vec![
        ("publish_id", Json::string("dryrun-recovered")),
        ("post_url", Json::Null),
        ("status", Json::string("published")),
        (
            "metadata",
            Json::object(vec![("dry_run", Json::from(true))]),
        ),
    ]);
    let ledger = Json::object(vec![(
        key.as_str(),
        Json::object(vec![
            ("receipt", receipt),
            ("plan_id", Json::string(&plan_id_value)),
            ("item_id", Json::string(&iid)),
            ("at", Json::string("2026-12-28T16:59:56Z")),
        ]),
    )]);
    studio::write_json(
        &harness.app_data.join("studio").join("publish-ledger.json"),
        &ledger,
    );
    harness.tick("2026-12-28T17:00:02Z");
    let plan = read_plan(&harness, &id);
    let item = find_item(&plan, &iid);
    assert_eq!(field_str(item, "state"), "published");
    assert_eq!(
        item.get("provider")
            .and_then(|p| p.get("publish_id"))
            .and_then(Json::as_str),
        Some("dryrun-recovered")
    );
    assert_eq!(
        item.get("provider")
            .and_then(|p| p.get("attempts"))
            .and_then(Json::as_u64),
        Some(1)
    );
    assert_eq!(ledger_entries(&harness), 1);
}

#[test]
fn token_expiry_and_reauth_states_are_detected() {
    let harness = Harness::new("studio-token-state");
    let account = Json::object(vec![
        ("platform", Json::string("youtube")),
        ("account_id", Json::string("acct_expire")),
        ("label", Json::string("Expiring channel")),
    ]);
    let (status, view) = post_json(harness.port, "/v1/studio/accounts", &account);
    assert_eq!(status, 200, "{view}");
    let accounts_file = harness.app_data.join("studio").join("accounts.json");
    let mut doc =
        hutch_daemon::json::parse(&std::fs::read_to_string(&accounts_file).expect("accounts"))
            .expect("json");
    if let Some(Json::Array(accounts)) = doc.get_mut("accounts")
        && let Some(Json::Object(entry)) = accounts.first_mut()
        && let Some(existing) = entry.iter_mut().find(|(key, _)| key == "reauth_required")
    {
        existing.1 = Json::from(true);
    }
    studio::write_json(&accounts_file, &doc);
    let (status, listed) = get_json(harness.port, "/v1/studio/accounts");
    assert_eq!(status, 200, "{listed}");
    let first = listed.as_array().and_then(|a| a.first()).expect("account");
    assert_eq!(field_str(first, "expiry_state"), "reauth_required");
    let (status, removed) = studio::delete_json(harness.port, "/v1/studio/accounts/acct_expire");
    assert_eq!(status, 200, "{removed}");
    assert_eq!(removed.get("removed").and_then(Json::as_bool), Some(true));
}
