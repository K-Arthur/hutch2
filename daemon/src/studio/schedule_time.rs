//! Local-time schedule arithmetic for Creator Studio posts. UTC instants stay
//! the source of truth; daily slots in an IANA timezone keep their wall-clock
//! time across DST transitions and the auto-publish daily cap resets at local
//! midnight rather than UTC midnight.

use crate::scheduler::{Timezone, civil_from_days, days_from_civil, format_utc, parse_utc};

const DAY_SECONDS: u64 = 86_400;

/// Add `index` intervals to an RFC3339 UTC start. Non-daily intervals are
/// exact elapsed seconds; daily intervals in a named timezone preserve the
/// local wall-clock time (spring-forward gaps fall back to elapsed seconds,
/// fall-back repeats choose the earlier occurrence).
pub fn add_schedule_slot(
    start_utc: &str,
    interval_seconds: u64,
    index: usize,
    timezone: &str,
) -> Option<String> {
    let start_epoch = parse_utc(start_utc).ok()?;
    if index == 0 {
        return Some(start_utc.to_string());
    }
    if interval_seconds == DAY_SECONDS
        && timezone != "UTC"
        && let Some(epoch) = add_local_days(start_epoch, index, timezone)
    {
        return Some(format_utc(epoch));
    }
    let seconds = i128::from(interval_seconds) * index as i128;
    let epoch = i64::try_from(i128::from(start_epoch).checked_add(seconds)?).ok()?;
    Some(format_utc(epoch))
}

fn add_local_days(start_epoch: i64, days: usize, timezone: &str) -> Option<i64> {
    let zone = Timezone::load(timezone).ok()?;
    let moment = zone.local(start_epoch);
    let base_days =
        days_from_civil([moment.year, i64::from(moment.month), i64::from(moment.day)]).ok()?;
    let target = base_days.checked_add(i64::try_from(days).ok()?)?;
    let (year, month, day) = civil_from_days(target);
    let parts = [
        year,
        i64::from(month),
        i64::from(day),
        i64::from(moment.hour),
        i64::from(moment.minute),
        i64::from(moment.second),
    ];
    zone.resolve_local(parts).ok()?.first().copied()
}

/// Calendar date (`YYYY-MM-DD`) of a UTC epoch in `timezone`, falling back to
/// UTC when the zone name cannot be loaded.
pub fn local_day_key(epoch: i64, timezone: &str) -> String {
    if timezone != "UTC"
        && let Ok(zone) = Timezone::load(timezone)
    {
        let moment = zone.local(epoch);
        return format!("{:04}-{:02}-{:02}", moment.year, moment.month, moment.day);
    }
    format_utc(epoch)[..10].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daily_slot_keeps_wall_clock_across_spring_forward_and_fall_back() {
        let spring = add_schedule_slot(
            "2026-03-07T17:00:00Z",
            DAY_SECONDS,
            1,
            "America/Los_Angeles",
        )
        .expect("spring slot");
        assert_eq!(spring, "2026-03-08T16:00:00Z");
        let fall = add_schedule_slot(
            "2026-10-31T16:00:00Z",
            DAY_SECONDS,
            1,
            "America/Los_Angeles",
        )
        .expect("fall slot");
        assert_eq!(fall, "2026-11-01T17:00:00Z");
    }

    #[test]
    fn non_daily_and_zero_index_slots_are_exact_or_unchanged() {
        assert_eq!(
            add_schedule_slot("2026-03-07T17:00:00Z", 3600, 2, "America/Los_Angeles").as_deref(),
            Some("2026-03-07T19:00:00Z")
        );
        assert_eq!(
            add_schedule_slot(
                "2026-03-07T17:00:00Z",
                DAY_SECONDS,
                0,
                "America/Los_Angeles"
            )
            .as_deref(),
            Some("2026-03-07T17:00:00Z")
        );
    }

    #[test]
    fn local_day_key_uses_the_zone_date_not_the_utc_prefix() {
        let late_utc = parse_utc("2026-12-28T07:30:00Z").expect("epoch");
        assert_eq!(local_day_key(late_utc, "America/Los_Angeles"), "2026-12-27");
        assert_eq!(local_day_key(late_utc, "UTC"), "2026-12-28");
        assert_eq!(local_day_key(late_utc, "Missing/Zone"), "2026-12-28");
    }
}
