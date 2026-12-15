const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const SHORT_MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

pub fn describe(expression: &str, timezone: &str) -> String {
    let parts: Vec<&str> = expression.split_whitespace().collect();
    let zone = format!(" ({timezone})");
    if parts.len() != 5 {
        return format!("on the schedule \"{expression}\"{zone}");
    }
    let (minute, hour, day, month, weekday) = (parts[0], parts[1], parts[2], parts[3], parts[4]);
    if minute == "*" && hour == "*" && day == "*" && month == "*" && weekday == "*" {
        return format!("every minute{zone}");
    }
    let Some(minute) = numeric(minute) else {
        return format!("on the schedule \"{expression}\"{zone}");
    };
    let Some(hour) = numeric(hour) else {
        return format!("on the schedule \"{expression}\"{zone}");
    };
    if day == "*" && month == "*" && weekday == "*" {
        return format!("every day at {:02}:{:02}{zone}", hour, minute);
    }
    if day == "*" && month == "*" {
        if let Some(index) = numeric(weekday)
            && let Some(name) = WEEKDAYS.get((index % 7) as usize)
        {
            return format!("every {name} at {:02}:{:02}{zone}", hour, minute);
        }
        return format!("on the schedule \"{expression}\"{zone}");
    }
    if weekday == "*" {
        let month_name = numeric(month)
            .and_then(|value| value.checked_sub(1))
            .and_then(|index| MONTHS.get(index as usize));
        if let (Some(day), Some(month_name)) = (numeric(day), month_name) {
            return format!("at {:02}:{:02} on {day} {month_name}{zone}", hour, minute);
        }
    }
    format!("on the schedule \"{expression}\"{zone}")
}

pub fn sentence(expression: &str, timezone: &str, local: Option<&str>) -> String {
    let base = format!("Scheduled to run {}.", describe(expression, timezone));
    match local.filter(|value| !value.is_empty()) {
        Some(local) => format!("{base} Last scheduled time: {local} local."),
        None => base,
    }
}

fn numeric(value: &str) -> Option<u32> {
    if value.is_empty() || !value.chars().all(|character| character.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

pub fn short_date(value: &str) -> String {
    let head: String = value.chars().take(10).collect();
    let parts: Vec<&str> = head.split('-').collect();
    if parts.len() != 3 {
        return value.to_string();
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        parts[0].parse::<u32>(),
        parts[1].parse::<usize>(),
        parts[2].parse::<u32>(),
    ) else {
        return value.to_string();
    };
    let Some(month_name) = month
        .checked_sub(1)
        .and_then(|index| SHORT_MONTHS.get(index))
    else {
        return value.to_string();
    };
    format!("{day} {month_name} {year}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_daily_and_dated_cron() {
        assert_eq!(
            describe("0 7 * * *", "America/Vancouver"),
            "every day at 07:00 (America/Vancouver)"
        );
        assert_eq!(
            describe("15 10 15 12 *", "America/Vancouver"),
            "at 10:15 on 15 December (America/Vancouver)"
        );
        assert_eq!(describe("* * * * *", "UTC"), "every minute (UTC)");
        assert_eq!(describe("30 9 * * 1", "UTC"), "every Monday at 09:30 (UTC)");
    }

    #[test]
    fn formats_iso_dates_for_people() {
        assert_eq!(short_date("2027-01-01T00:00:00Z"), "1 Jan 2027");
        assert_eq!(short_date("not-a-date"), "not-a-date");
    }
}
