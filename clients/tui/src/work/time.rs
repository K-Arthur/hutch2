use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

pub fn parse_rfc3339_secs(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() < 19
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || (bytes[10] != b'T' && bytes[10] != b' ')
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let year = value[0..4].parse::<i64>().ok()?;
    let month = value[5..7].parse::<i64>().ok()?;
    let day = value[8..10].parse::<i64>().ok()?;
    let hour = value[11..13].parse::<i64>().ok()?;
    let minute = value[14..16].parse::<i64>().ok()?;
    let second = value[17..19].parse::<i64>().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }
    let mut secs = days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second;
    let tail = &value[19..];
    let zone = tail
        .find(['Z', 'z', '+', '-'])
        .map(|index| &tail[index..])
        .unwrap_or("");
    if zone.len() >= 6 && (zone.starts_with('+') || zone.starts_with('-')) {
        let sign = if zone.starts_with('+') { 1 } else { -1 };
        let offset_hours = zone[1..3].parse::<i64>().ok()?;
        let offset_minutes = zone[4..6].parse::<i64>().ok()?;
        secs -= sign * (offset_hours * 3_600 + offset_minutes * 60);
    }
    Some(secs)
}

pub fn parse_rfc3339_millis(value: &str) -> Option<i64> {
    let secs = parse_rfc3339_secs(value)?;
    let bytes = value.as_bytes();
    let mut millis = 0i64;
    if bytes.get(19) == Some(&b'.') {
        let mut digits = 0usize;
        for byte in &bytes[20..] {
            if !byte.is_ascii_digit() || digits >= 3 {
                break;
            }
            millis = millis * 10 + i64::from(byte - b'0');
            digits += 1;
        }
        while digits < 3 {
            millis *= 10;
            digits += 1;
        }
    }
    Some(secs * 1000 + millis)
}

pub fn duration_text(started: Option<&str>, ended: Option<&str>) -> String {
    let (Some(start), Some(end)) = (started, ended) else {
        return "duration unknown".to_string();
    };
    let (Some(start_ms), Some(end_ms)) = (parse_rfc3339_millis(start), parse_rfc3339_millis(end))
    else {
        return "duration unknown".to_string();
    };
    let elapsed = end_ms - start_ms;
    if elapsed < 0 {
        return "duration unknown".to_string();
    }
    if elapsed < 60_000 {
        format!("{:.1}s", elapsed as f64 / 1000.0)
    } else {
        let secs = elapsed / 1000;
        format!("{}m {}s", secs / 60, secs % 60)
    }
}

pub fn is_expired(expires_at: &str, now: i64) -> bool {
    parse_rfc3339_secs(expires_at).is_some_and(|expires| expires <= now)
}

pub fn rfc3339_after(seconds: i64) -> String {
    format_rfc3339(now_secs() + seconds)
}

pub fn format_rfc3339(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = of_day / 3_600;
    let minute = (of_day % 3_600) / 60;
    let second = of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.000Z")
}

pub fn countdown(expires_at: &str, now: i64) -> String {
    let Some(expires) = parse_rfc3339_secs(expires_at) else {
        return "expiry unknown".to_string();
    };
    let remaining = expires - now;
    if remaining <= 0 {
        return "expired".to_string();
    }
    let hours = remaining / 3_600;
    let minutes = (remaining % 3_600) / 60;
    let seconds = remaining % 60;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

pub fn short_time(timestamp: &str) -> String {
    timestamp.get(11..16).unwrap_or("").to_string()
}

pub fn short_date(timestamp: &str) -> String {
    let Some(month) = timestamp
        .get(5..7)
        .and_then(|value| value.parse::<u32>().ok())
    else {
        return timestamp.to_string();
    };
    let Some(day) = timestamp.get(8..10) else {
        return timestamp.to_string();
    };
    let names = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let name = names
        .get(month.saturating_sub(1) as usize)
        .copied()
        .unwrap_or("Jan");
    format!("{name} {day}")
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - if month <= 2 { 1 } else { 0 };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let adjusted_month = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * adjusted_month + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    (
        year + if month <= 2 { 1 } else { 0 },
        month as u32,
        day as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_round_trips_and_counts_down() {
        let secs = parse_rfc3339_secs("2026-12-15T12:00:00.000Z").expect("timestamp");
        let text = format_rfc3339(secs);
        assert_eq!(text, "2026-12-15T12:00:00.000Z");
        assert_eq!(parse_rfc3339_secs(&text), Some(secs));
        assert_eq!(countdown(&format_rfc3339(secs + 272), secs), "04:32");
        assert_eq!(countdown(&format_rfc3339(secs - 1), secs), "expired");
        assert!(is_expired(&text, secs + 1));
        assert_eq!(short_date(&text), "Dec 15");
    }
}
