use super::clock::{civil_from_days, days_from_civil, days_in_month, weekday};
use super::timezone::Timezone;

const HORIZON_DAYS: i64 = 3_660;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cron {
    expression: String,
    minutes: Vec<u32>,
    hours: Vec<u32>,
    days: Vec<u32>,
    months: Vec<u32>,
    weekdays: Vec<u32>,
    days_wildcard: bool,
    weekdays_wildcard: bool,
}

impl Cron {
    pub fn parse(expression: &str) -> Result<Self, String> {
        let fields: Vec<&str> = expression.split_whitespace().collect();
        if fields.len() != 5 {
            return Err(format!("cron expression {expression:?} needs five fields"));
        }
        let minute = parse_field(fields[0], 0, 59, "minute", false)?;
        let hour = parse_field(fields[1], 0, 23, "hour", false)?;
        let day = parse_field(fields[2], 1, 31, "day", false)?;
        let month = parse_field(fields[3], 1, 12, "month", false)?;
        let weekday = parse_field(fields[4], 0, 7, "weekday", true)?;
        Ok(Self {
            expression: expression.trim().to_string(),
            minutes: minute.values,
            hours: hour.values,
            days: day.values,
            months: month.values,
            weekdays: weekday.values,
            days_wildcard: day.wildcard,
            weekdays_wildcard: weekday.wildcard,
        })
    }

    pub fn expression(&self) -> &str {
        &self.expression
    }

    pub fn next_after(&self, zone: &Timezone, after_utc: i64) -> Result<Option<i64>, String> {
        let local = zone.local(after_utc);
        let start_days =
            days_from_civil([local.year, i64::from(local.month), i64::from(local.day)])?;
        let mut start_minute = i64::from(local.hour) * 60 + i64::from(local.minute) + 1;
        let mut days = start_days;
        if start_minute >= 1_440 {
            start_minute -= 1_440;
            days += 1;
        }
        for offset in 0..HORIZON_DAYS {
            let current_days = days + offset;
            let (year, month, day) = civil_from_days(current_days);
            if self.day_matches(current_days, year, month, day) {
                let lower = if offset == 0 { start_minute } else { 0 };
                if let Some(utc) = self.find_day(zone, after_utc, year, month, day, lower)? {
                    return Ok(Some(utc));
                }
            }
        }
        Ok(None)
    }

    fn day_matches(&self, days: i64, year: i64, month: u32, day: u32) -> bool {
        let day_of_month = i64::from(day) <= i64::from(days_in_month(year, month));
        let dom = self.days.contains(&day);
        let dow = self.weekdays.contains(&weekday(days));
        let month_ok = self.months.contains(&month);
        if !month_ok || !day_of_month {
            return false;
        }
        match (self.days_wildcard, self.weekdays_wildcard) {
            (true, true) => true,
            (true, false) => dow,
            (false, true) => dom,
            (false, false) => dom || dow,
        }
    }

    fn find_day(
        &self,
        zone: &Timezone,
        after_utc: i64,
        year: i64,
        month: u32,
        day: u32,
        lower_minute: i64,
    ) -> Result<Option<i64>, String> {
        for hour in &self.hours {
            for minute in &self.minutes {
                let minute_of_day = i64::from(*hour) * 60 + i64::from(*minute);
                if minute_of_day < lower_minute {
                    continue;
                }
                let parts = [
                    year,
                    i64::from(month),
                    i64::from(day),
                    i64::from(*hour),
                    i64::from(*minute),
                    0,
                ];
                for utc in zone.resolve_local(parts)? {
                    if utc > after_utc {
                        return Ok(Some(utc));
                    }
                }
            }
        }
        Ok(None)
    }
}

struct ParsedField {
    values: Vec<u32>,
    wildcard: bool,
}

fn parse_field(
    text: &str,
    minimum: u32,
    maximum: u32,
    name: &str,
    weekday: bool,
) -> Result<ParsedField, String> {
    if text.is_empty() {
        return Err(format!("cron {name} field is empty"));
    }
    let mut values = Vec::new();
    let wildcard = text == "*";
    for item in text.split(',') {
        if item.is_empty() {
            return Err(format!("cron {name} field has an empty item"));
        }
        values.extend(parse_item(item, minimum, maximum, name, weekday)?);
    }
    values.sort_unstable();
    values.dedup();
    Ok(ParsedField { values, wildcard })
}

fn parse_item(
    item: &str,
    minimum: u32,
    maximum: u32,
    name: &str,
    weekday: bool,
) -> Result<Vec<u32>, String> {
    let (base, step) = match item.split_once('/') {
        Some((base, step)) => {
            let step: u32 = step
                .parse()
                .map_err(|_| format!("cron {name} field has an invalid step"))?;
            if step == 0 {
                return Err(format!("cron {name} field step must be positive"));
            }
            (base, Some(step))
        }
        None => (item, None),
    };
    let (start, end) = if base == "*" {
        (minimum, maximum)
    } else if let Some((left, right)) = base.split_once('-') {
        let start = parse_value(left, minimum, maximum, name, weekday)?;
        let end = parse_value(right, minimum, maximum, name, weekday)?;
        if start > end {
            return Err(format!("cron {name} field range {base} is reversed"));
        }
        (start, end)
    } else {
        let single = parse_value(base, minimum, maximum, name, weekday)?;
        let end = if step.is_some() { maximum } else { single };
        (single, end)
    };
    let step = step.unwrap_or(1);
    let mut values = Vec::new();
    let mut current = start;
    while current <= end {
        let stored = if weekday && current == 7 { 0 } else { current };
        values.push(stored);
        current = current.saturating_add(step);
    }
    Ok(values)
}

fn parse_value(
    text: &str,
    minimum: u32,
    maximum: u32,
    name: &str,
    weekday: bool,
) -> Result<u32, String> {
    let value: u32 = text
        .parse()
        .map_err(|_| format!("cron {name} field has an invalid value {text:?}"))?;
    let allowed_max = if weekday { 7 } else { maximum };
    if value < minimum || value > allowed_max {
        return Err(format!("cron {name} field value {value} is out of range"));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::schedule::clock::{format_utc, parse_utc};

    #[test]
    fn next_daily_run_follows_vancouver_wall_clock() {
        let cron = Cron::parse("0 7 * * *").expect("cron");
        let zone = Timezone::load("America/Vancouver").expect("zone");
        let after = parse_utc("2026-03-07T15:00:00Z").expect("time");
        let next = cron
            .next_after(&zone, after)
            .expect("next")
            .expect("occurrence");
        assert_eq!(format_utc(next), "2026-03-08T14:00:00Z");
        let after = parse_utc("2026-12-14T14:00:00Z").expect("time");
        let next = cron
            .next_after(&zone, after)
            .expect("next")
            .expect("occurrence");
        assert_eq!(format_utc(next), "2026-12-15T14:00:00Z");
    }

    #[test]
    fn dst_gap_is_skipped_and_repeated_wall_time_fires_once() {
        let gap = Cron::parse("30 2 * * *").expect("cron");
        let zone = Timezone::load("America/Vancouver").expect("zone");
        let after = parse_utc("2026-03-08T10:00:00Z").expect("time");
        let next = gap
            .next_after(&zone, after)
            .expect("next")
            .expect("occurrence");
        assert_eq!(format_utc(next), "2026-03-09T09:30:00Z");
        let fold = Cron::parse("30 1 * * *").expect("cron");
        let after = parse_utc("2026-11-01T07:00:00Z").expect("time");
        let next = fold
            .next_after(&zone, after)
            .expect("next")
            .expect("occurrence");
        assert_eq!(format_utc(next), "2026-11-01T08:30:00Z");
        let repeat = fold
            .next_after(&zone, next)
            .expect("next")
            .expect("occurrence");
        assert!(repeat > next);
    }

    #[test]
    fn rejects_invalid_expressions() {
        assert!(Cron::parse("* * *").is_err());
        assert!(Cron::parse("61 * * * *").is_err());
        assert!(Cron::parse("*/0 * * * *").is_err());
        assert!(Cron::parse("5-1 * * * *").is_err());
    }
}
