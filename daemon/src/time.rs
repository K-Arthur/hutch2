use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub fn now_rfc3339() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    rfc3339_from_unix(seconds)
}

pub fn unix_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0)
}

pub fn add_seconds(timestamp: &str, seconds: u64) -> Option<String> {
    shift_seconds(timestamp, i64::try_from(seconds).ok()?)
}

/// Subtract `seconds` from a UTC RFC3339 timestamp, keeping any fraction.
pub fn subtract_seconds(timestamp: &str, seconds: u64) -> Option<String> {
    shift_seconds(timestamp, -i64::try_from(seconds).ok()?)
}

fn shift_seconds(timestamp: &str, delta: i64) -> Option<String> {
    let (date, time) = timestamp.split_once('T')?;
    let (clock, fraction) = split_fraction(time.strip_suffix('Z')?)?;
    let days = days_from_civil(parse_component(date, '-', 3)?);
    let (hour, minute, second) = parse_clock(clock)?;
    let total = days
        .checked_mul(86_400)?
        .checked_add(i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(second))?;
    let total = total.checked_add(delta)?;
    Some(format_rfc3339(total, fraction))
}

/// Parse a UTC RFC3339 timestamp into milliseconds since the Unix epoch.
pub fn parse_millis(value: &str) -> Option<i64> {
    let (date, time) = value.split_once('T')?;
    let (clock, fraction) = split_fraction(time.strip_suffix('Z')?)?;
    let days = days_from_civil(parse_component(date, '-', 3)?);
    let (hour, minute, second) = parse_clock(clock)?;
    let millis = parse_fraction(fraction)?;
    days.checked_mul(86_400)?
        .checked_add(i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(second))?
        .checked_mul(1_000)?
        .checked_add(millis)
}

fn parse_fraction(fraction: &str) -> Option<i64> {
    if fraction.is_empty() {
        return Some(0);
    }
    if !fraction.chars().all(|character| character.is_ascii_digit()) {
        return None;
    }
    let digits = &fraction[..fraction.len().min(3)];
    let padded = format!("{digits:0<3}");
    padded.parse().ok()
}

/// Time remaining until a UTC RFC3339 timestamp, or zero when it has passed.
pub fn duration_until(timestamp: &str) -> Option<Duration> {
    let target = parse_millis(timestamp)?;
    let now = i64::try_from(unix_millis()).ok()?;
    let delta = target.saturating_sub(now);
    Some(Duration::from_millis(u64::try_from(delta.max(0)).ok()?))
}

fn split_fraction(time: &str) -> Option<(&str, &str)> {
    match time.split_once('.') {
        Some((clock, fraction)) => Some((clock, fraction)),
        None => Some((time, "")),
    }
}

fn parse_clock(clock: &str) -> Option<(u32, u32, u32)> {
    let fields = clock.split(':').collect::<Vec<_>>();
    if fields.len() != 3 {
        return None;
    }
    Some((
        fields[0].parse().ok()?,
        fields[1].parse().ok()?,
        fields[2].parse().ok()?,
    ))
}

fn parse_component(text: &str, separator: char, count: usize) -> Option<[i64; 3]> {
    let fields = text
        .split(separator)
        .map(str::parse::<i64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if fields.len() != count {
        return None;
    }
    Some([fields[0], fields[1], fields[2]])
}

fn format_rfc3339(total: i64, fraction: &str) -> String {
    let days = total.div_euclid(86_400);
    let remainder = total.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = remainder / 3_600;
    let minute = (remainder % 3_600) / 60;
    let second = remainder % 60;
    if fraction.is_empty() {
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
    } else {
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{fraction}Z")
    }
}

pub fn rfc3339_from_unix(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let remainder = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = remainder / 3_600;
    let minute = (remainder % 3_600) / 60;
    let second = remainder % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn days_from_civil([year, month, day]: [i64; 3]) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_prime = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted / 146_097
    } else {
        (shifted - 146_096) / 146_097
    };
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    (year, month as u32, day as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_timestamps() {
        assert_eq!(rfc3339_from_unix(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339_from_unix(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(rfc3339_from_unix(1_767_225_600), "2026-01-01T00:00:00Z");
    }

    #[test]
    fn adds_seconds_across_a_day_and_keeps_fraction() {
        assert_eq!(
            add_seconds("2026-12-11T13:15:33.022969Z", 3_600),
            Some("2026-12-11T14:15:33.022969Z".to_string())
        );
        assert_eq!(
            add_seconds("2026-12-31T23:59:59Z", 1),
            Some("2027-01-01T00:00:00Z".to_string())
        );
        assert_eq!(add_seconds("not-a-time", 1), None);
    }
}
