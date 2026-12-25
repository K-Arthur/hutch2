use super::*;
use crate::json::{Json, parse};
use crate::scheduler::Timezone;

fn policy(json: &str) -> OffPeakPolicy {
    OffPeakPolicy::parse(Some(&parse(json).expect("json"))).expect("policy")
}

#[test]
fn parses_windows_and_rejects_bad_shapes() {
    let value = policy(
        r#"{"enabled":true,"timezone":"UTC","windows":[{"days":["mon","tue","wed","thu","fri"],"start":"22:00","end":"06:00"}],"applies_to":["batch_background"],"max_defer_seconds":28800}"#,
    );
    assert!(value.enabled);
    assert_eq!(value.windows.len(), 1);
    assert_eq!(value.windows[0].days, vec![0, 1, 2, 3, 4]);
    assert_eq!(value.windows[0].start, 22 * 60);
    for bad in [
        r#"{"windows":[{"days":["funday"],"start":"22:00","end":"06:00"}]}"#,
        r#"{"windows":[{"days":["mon"],"start":"25:00","end":"06:00"}]}"#,
        r#"{"windows":[{"days":["mon"],"start":"22:00","end":"06:00"}],"max_defer_seconds":9999999}"#,
        r#"{"timezone":"Not/AZone","windows":[]}"#,
        r#"{"unknown":true}"#,
    ] {
        assert!(
            OffPeakPolicy::parse(Some(&parse(bad).expect("json"))).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn interactive_and_ineligible_work_never_defers() {
    let value = policy(
        r#"{"timezone":"UTC","windows":[{"days":["mon","tue","wed","thu","fri"],"start":"22:00","end":"23:00"}],"applies_to":["background_routine"],"max_defer_seconds":3600}"#,
    );
    let afternoon = crate::scheduler::parse_utc("2026-12-24T15:00:00Z").expect("epoch");
    assert_eq!(
        value
            .evaluate(afternoon, "background_routine", false)
            .expect("evaluate"),
        OffPeakDecision::RunNow
    );
    assert_eq!(
        value
            .evaluate(afternoon, "default_agent", true)
            .expect("evaluate"),
        OffPeakDecision::RunNow
    );
}

#[test]
fn defers_to_next_window_and_skips_when_too_far() {
    let value = policy(
        r#"{"timezone":"UTC","windows":[{"days":["thu"],"start":"22:00","end":"23:00"}],"applies_to":["background_routine"],"max_defer_seconds":28800}"#,
    );
    let afternoon = crate::scheduler::parse_utc("2026-12-24T15:00:00Z").expect("epoch");
    let decision = value
        .evaluate(afternoon, "background_routine", true)
        .expect("evaluate");
    let OffPeakDecision::Deferred {
        until,
        seconds,
        window_index,
    } = decision
    else {
        panic!("expected deferral, got {decision:?}");
    };
    assert_eq!(until, "2026-12-24T22:00:00Z");
    assert_eq!(seconds, 7 * 3_600);
    assert_eq!(window_index, 0);
    let inside = crate::scheduler::parse_utc("2026-12-24T22:30:00Z").expect("epoch");
    assert_eq!(
        value
            .evaluate(inside, "background_routine", true)
            .expect("evaluate"),
        OffPeakDecision::RunNow
    );
    let short = policy(
        r#"{"timezone":"UTC","windows":[{"days":["thu"],"start":"22:00","end":"23:00"}],"applies_to":["background_routine"],"max_defer_seconds":60}"#,
    );
    let skipped = short
        .evaluate(afternoon, "background_routine", true)
        .expect("evaluate");
    match skipped {
        OffPeakDecision::Skipped {
            reason,
            next_window,
            ..
        } => {
            assert!(reason.contains("off_peak_skipped"));
            assert_eq!(next_window.as_deref(), Some("2026-12-24T22:00:00Z"));
        }
        other => panic!("expected skipped, got {other:?}"),
    }
}

#[test]
fn wrapped_windows_and_fixed_timezone_offsets_work() {
    let value = policy(
        r#"{"timezone":"UTC-08:00","windows":[{"days":["wed"],"start":"22:00","end":"06:00"}],"applies_to":["background_routine"],"max_defer_seconds":3600}"#,
    );
    let late_wednesday = crate::scheduler::parse_utc("2026-12-24T07:00:00Z").expect("epoch");
    assert_eq!(
        value
            .evaluate(late_wednesday, "background_routine", true)
            .expect("evaluate"),
        OffPeakDecision::RunNow
    );
    let early_thursday = crate::scheduler::parse_utc("2026-12-24T13:00:00Z").expect("epoch");
    assert_eq!(
        value
            .evaluate(early_thursday, "background_routine", true)
            .expect("evaluate"),
        OffPeakDecision::RunNow
    );
}

#[test]
fn dst_gap_resolves_without_sticking() {
    if Timezone::load("America/Vancouver").is_err() {
        return;
    }
    let value = policy(
        r#"{"timezone":"America/Vancouver","windows":[{"days":["sun"],"start":"02:30","end":"03:30"}],"applies_to":["background_routine"],"max_defer_seconds":7200}"#,
    );
    let before_gap = crate::scheduler::parse_utc("2026-03-08T09:30:00Z").expect("epoch");
    let decision = value
        .evaluate(before_gap, "background_routine", true)
        .expect("evaluate");
    match decision {
        OffPeakDecision::Deferred { until, .. } => {
            assert!(until.as_str() <= "2026-03-08T10:30:00Z", "{until}");
        }
        OffPeakDecision::Skipped { .. } => {}
        other => panic!("unexpected decision {other:?}"),
    }
    let in_dst_window = crate::scheduler::parse_utc("2026-03-08T10:29:00Z").expect("epoch");
    assert_eq!(
        value
            .evaluate(in_dst_window, "background_routine", true)
            .expect("evaluate"),
        OffPeakDecision::RunNow
    );
    assert_eq!(
        OffPeakDecision::RunNow
            .to_json()
            .get("decision")
            .and_then(Json::as_str),
        Some("run_now")
    );
}
