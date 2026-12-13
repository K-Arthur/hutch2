pub fn parse_epoch(value: &str) -> Option<i64> {
    let (date, time) = value.split_once('T')?;
    let (clock, _fraction) = match time.strip_suffix('Z')?.split_once('.') {
        Some((clock, fraction)) => (clock, Some(fraction)),
        None => (time.strip_suffix('Z')?, None),
    };
    let days = days_from_civil(parse_components(date, '-', 3)?);
    let (hour, minute, second) = parse_clock(clock)?;
    days.checked_mul(86_400)?
        .checked_add(i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(second))
}

pub fn parse_millis(value: &str) -> Option<i64> {
    let (date, time) = value.split_once('T')?;
    let time = time.strip_suffix('Z')?;
    let (clock, fraction) = match time.split_once('.') {
        Some((clock, fraction)) => (clock, fraction),
        None => (time, ""),
    };
    let days = days_from_civil(parse_components(date, '-', 3)?);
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

/// An unparsable expiry is treated as expired: a rule that cannot prove it is
/// live fails closed.
pub fn is_expired(expires_at: &str, now: &str) -> bool {
    match (parse_millis(expires_at), parse_millis(now)) {
        (Some(expires_at), Some(now)) => expires_at <= now,
        _ => true,
    }
}

pub fn add_seconds(timestamp: &str, seconds: u64) -> Option<String> {
    let base = parse_epoch(timestamp)?;
    Some(format_epoch(
        base.checked_add(i64::try_from(seconds).ok()?)?,
    ))
}

pub fn format_epoch(total: i64) -> String {
    let days = total.div_euclid(86_400);
    let remainder = total.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = remainder / 3_600;
    let minute = (remainder % 3_600) / 60;
    let second = remainder % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn parse_components(text: &str, separator: char, count: usize) -> Option<[i64; 3]> {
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
    fn parses_and_formats_utc() {
        assert_eq!(parse_epoch("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_epoch("2026-12-11T13:15:33.022969Z"),
            Some(1_796_994_933)
        );
        assert_eq!(format_epoch(1_796_994_933), "2026-12-11T13:15:33Z");
    }

    #[test]
    fn adds_across_days() {
        assert_eq!(
            add_seconds("2026-12-31T23:59:59Z", 1),
            Some("2027-01-01T00:00:00Z".to_string())
        );
        assert_eq!(add_seconds("not-a-time", 1), None);
    }

    #[test]
    fn compares_expiry_with_sub_second_precision() {
        assert!(!is_expired(
            "2026-12-11T13:15:34.500Z",
            "2026-12-11T13:15:34Z"
        ));
        assert!(is_expired("2026-12-11T13:15:33Z", "2026-12-11T13:15:34Z"));
    }
}
