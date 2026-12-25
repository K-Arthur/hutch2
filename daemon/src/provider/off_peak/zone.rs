//! Local wall-clock conversion for off-peak window checks (UTC, fixed offset
//! and TZif timezone rules).

use crate::scheduler::Timezone;

pub(super) enum Zone {
    Utc,
    Fixed(i32),
    Tz(Timezone),
}

pub(super) struct LocalParts {
    pub(super) weekday: u32,
    pub(super) hour: u32,
    pub(super) minute: u32,
}

impl Zone {
    pub(super) fn parse(name: &str) -> Result<Self, String> {
        let name = name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("UTC") {
            return Ok(Self::Utc);
        }
        if let Some(rest) = name
            .strip_prefix("UTC+")
            .or_else(|| name.strip_prefix("UTC-"))
        {
            let sign = if name.starts_with("UTC+") { 1 } else { -1 };
            let Some((hours, minutes)) = rest.split_once(':') else {
                return Err(format!("off_peak: timezone {name} must be UTC+HH:MM"));
            };
            let hours: i32 = hours
                .parse()
                .map_err(|_| format!("off_peak: timezone {name} must be UTC+HH:MM"))?;
            let minutes: i32 = minutes
                .parse()
                .map_err(|_| format!("off_peak: timezone {name} must be UTC+HH:MM"))?;
            if hours > 14 || minutes > 59 {
                return Err(format!("off_peak: timezone offset {name} is out of range"));
            }
            return Ok(Self::Fixed(sign * (hours * 3_600 + minutes * 60)));
        }
        Timezone::load(name).map(Self::Tz)
    }

    pub(super) fn local(&self, epoch: i64) -> LocalParts {
        match self {
            Self::Tz(zone) => {
                let moment = zone.local(epoch);
                let weekday = weekday_from_date(moment.year, moment.month, moment.day);
                LocalParts {
                    weekday,
                    hour: moment.hour,
                    minute: moment.minute,
                }
            }
            Self::Utc | Self::Fixed(_) => {
                let offset = match self {
                    Self::Fixed(seconds) => i64::from(*seconds),
                    _ => 0,
                };
                let total = epoch.saturating_add(offset);
                let days = total.div_euclid(86_400);
                let remainder = total.rem_euclid(86_400);
                LocalParts {
                    weekday: ((days + 3).rem_euclid(7)) as u32,
                    hour: (remainder / 3_600) as u32,
                    minute: ((remainder % 3_600) / 60) as u32,
                }
            }
        }
    }
}

fn weekday_from_date(year: i64, month: u32, day: u32) -> u32 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_prime = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * i64::from(month_prime) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    ((days + 3).rem_euclid(7)) as u32
}
