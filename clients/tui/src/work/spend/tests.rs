use super::*;
use serde_json::json;

fn tick(cost: Value, occurred_at: &str) -> Value {
    json!({"type": "budget.tick", "occurred_at": occurred_at, "payload": {"cost": cost}})
}

#[test]
fn known_unknown_and_missing_are_distinct() {
    let detail = RunDetail {
        events: vec![tick(
            json!({"computed_usd": 0.0042, "priced_tokens": 10, "unpriced_tokens": 0, "pricing_available": true}),
            "2026-12-15T10:00:00.000Z",
        )],
        ..RunDetail::default()
    };
    let known = run_spend(&detail);
    assert!(known.known);
    assert_eq!(known.label(), "$0.0042");
    let unknown = RunDetail {
        events: vec![tick(
            json!({"computed_usd": null, "priced_tokens": 0, "unpriced_tokens": 5, "pricing_available": false}),
            "2026-12-15T10:00:00.000Z",
        )],
        ..RunDetail::default()
    };
    assert!(run_spend(&unknown).has_unknown());
    assert_eq!(run_spend(&unknown).label(), "unknown");
    let missing = run_spend(&RunDetail::default());
    assert!(missing.missing);
    assert_eq!(missing.label(), "not recorded");
    assert_ne!(missing.label(), "$0.00");
}

#[test]
fn today_uses_tick_dates_and_marks_unloaded_detail_unknown() {
    let caps = CapsView {
        available: true,
        caps: crate::model::Caps {
            per_run_usd: Some(0.5),
            per_day_usd: Some(2.0),
            ..crate::model::Caps::default()
        },
        ..CapsView::default()
    };
    let run = RunSummary {
        id: "run-1".into(),
        bot_id: "default".into(),
        state: "completed".into(),
        terminal: true,
        prompt: "p".into(),
        created_at: "2026-12-15T09:00:00.000Z".into(),
        ..RunSummary::default()
    };
    let mut details = BTreeMap::new();
    details.insert(
            "run-1".into(),
            RunDetail {
                run: run.clone(),
                events: vec![
                    tick(
                        json!({"computed_usd": 0.25, "priced_tokens": 10, "unpriced_tokens": 0, "pricing_available": true}),
                        "2026-12-15T10:00:00.000Z",
                    ),
                    tick(
                        json!({"computed_usd": 0.10, "priced_tokens": 5, "unpriced_tokens": 0, "pricing_available": true}),
                        "2026-12-14T10:00:00.000Z",
                    ),
                ],
                ..RunDetail::default()
            },
        );
    let view = compute_spend(
        std::slice::from_ref(&run),
        &details,
        Some(&caps),
        "2026-12-15",
    );
    assert_eq!(view.today.label(), "$0.25");
    assert_eq!(view.runs[0].spend.label(), "$0.35");
    assert_eq!(view.day_cap_usd, Some(2.0));
    assert_eq!(view.per_run_cap_usd, Some(0.5));
    let unloaded = compute_spend(&[run], &BTreeMap::new(), Some(&caps), "2026-12-15");
    assert_eq!(unloaded.today.label(), "unknown");
    assert_eq!(unloaded.missing_today_details, 1);
}
