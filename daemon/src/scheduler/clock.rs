pub fn parse_utc(value: &str) -> Result<i64, String> {
    let (date, time) = value
        .split_once('T')
        .ok_or_else(|| format!("timestamp {value} has no T separator"))?;
    let time = time
        .strip_suffix('Z')
        .ok_or_else(|| format!("timestamp {value} is not UTC (missing Z)"))?;
    let clock = time.split('.').next().unwrap_or(time);
    let date = parse_numbers(date, '-', 3)?;
    let clock = parse_clock(clock)?;
    let days = days_from_civil([date[0], date[1], date[2]])?;
    let seconds = i64::from(clock.0) * 3_600 + i64::from(clock.1) * 60 + i64::from(clock.2);
    days.checked_mul(86_400)
        .and_then(|base| base.checked_add(seconds))
        .ok_or_else(|| format!("timestamp {value} is out of range"))
}

fn parse_numbers(text: &str, separator: char, count: usize) -> Result<Vec<i64>, String> {
    let values: Result<Vec<i64>, _> = text.split(separator).map(str::parse).collect();
    let values = values.map_err(|_| format!("invalid date component in {text}"))?;
    if values.len() != count {
        return Err(format!("expected {count} components in {text}"));
    }
    Ok(values)
}

fn parse_clock(clock: &str) -> Result<(u32, u32, u32), String> {
    let fields: Vec<&str> = clock.split(':').collect();
    if fields.len() != 3 {
        return Err(format!("invalid clock {clock}"));
    }
    let hour = fields[0]
        .parse()
        .map_err(|_| format!("invalid hour in {clock}"))?;
    let minute = fields[1]
        .parse()
        .map_err(|_| format!("invalid minute in {clock}"))?;
    let second = fields[2]
        .parse()
        .map_err(|_| format!("invalid second in {clock}"))?;
    if hour > 23 || minute > 59 || second > 59 {
        return Err(format!("clock {clock} is out of range"));
    }
    Ok((hour, minute, second))
}

pub fn format_utc(total: i64) -> String {
    let days = total.div_euclid(86_400);
    let remainder = total.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = remainder / 3_600;
    let minute = (remainder % 3_600) / 60;
    let second = remainder % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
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

pub fn days_from_civil([year, month, day]: [i64; 3]) -> Result<i64, String> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return Err(format!("invalid date {year:04}-{month:02}-{day:02}"));
    }
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_prime = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Ok(era * 146_097 + day_of_era - 719_468)
}

pub fn local_epoch(parts: &[i64; 6]) -> Result<i64, String> {
    let days = days_from_civil([parts[0], parts[1], parts[2]])?;
    let seconds = parts[3] * 3_600 + parts[4] * 60 + parts[5];
    days.checked_mul(86_400)
        .and_then(|base| base.checked_add(seconds))
        .ok_or_else(|| "local time is out of range".to_string())
}

pub fn weekday(days: i64) -> u32 {
    (days + 4).rem_euclid(7) as u32
}

pub fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
