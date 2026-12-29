//! Retry policy, Retry-After parsing and idempotency classification.

use super::{ProviderErrorInfo, ProviderErrorKind};

pub(super) fn header_retry_after(headers: &[(String, String)]) -> Option<u64> {
    headers.iter().find_map(|(name, value)| {
        if name.eq_ignore_ascii_case("retry-after") {
            parse_retry_after(value)
        } else {
            None
        }
    })
}

/// Parse `Retry-After` seconds (or a simple HTTP date in RFC 1123 form).
pub fn parse_retry_after(value: &str) -> Option<u64> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(seconds.min(86_400));
    }
    parse_http_date_seconds(value).map(|seconds| seconds.min(86_400))
}

fn parse_http_date_seconds(value: &str) -> Option<u64> {
    let mut parts = value.split_whitespace();
    let _weekday = parts.next()?;
    let day = parts.next()?.parse::<u32>().ok()?;
    let month = match parts.next()? {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let year = parts.next()?.parse::<i64>().ok()?;
    let time = parts.next()?;
    let mut clock = time.split(':');
    let hour = clock.next()?.parse::<u64>().ok()?;
    let minute = clock.next()?.parse::<u64>().ok()?;
    let second = clock.next()?;
    let second = second.strip_suffix("GMT").unwrap_or(second);
    let second = second.parse::<u64>().ok()?;
    let target = days_from_civil(year, month, day)? * 86_400
        + i64::try_from(hour * 3_600 + minute * 60 + second).ok()?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;
    u64::try_from((target - now).max(0)).ok()
}

fn days_from_civil(year: i64, month: u32, day: u32) -> Option<i64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let year = year - i64::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_index = i64::from(month) + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * month_index + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Some(era * 146_097 + day_of_era - 719_468)
}

/// Whether a request operation is safe to retry automatically.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetryClass {
    /// Idempotent metadata/list reads.
    SafeIdempotent,
    /// A billable generation request whose completion may be ambiguous.
    BillableGeneration,
}

/// Bounded retry policy for transient provider failures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryPolicy {
    pub max_attempts: u32,
    pub base_delay_ms: u64,
    pub max_delay_ms: u64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            base_delay_ms: 250,
            max_delay_ms: 4_000,
        }
    }
}

impl RetryPolicy {
    /// Whether another attempt may run after `attempt` (1-based) failed.
    pub fn should_retry(&self, error: &ProviderErrorInfo, attempt: u32) -> bool {
        error.retryable && attempt < self.max_attempts
    }

    /// Retry decision for an operation class. A billable generation is only
    /// retried when the provider explicitly rejected it before generation
    /// (rate limit, non-billing) and a `Retry-After` style backoff can be
    /// respected; ambiguous timeouts, 5xx and stream interruptions are never
    /// retried blindly because they could duplicate a billable operation.
    pub fn should_retry_class(
        &self,
        error: &ProviderErrorInfo,
        attempt: u32,
        class: RetryClass,
    ) -> bool {
        match class {
            RetryClass::SafeIdempotent => self.should_retry(error, attempt),
            RetryClass::BillableGeneration => {
                !error.billing
                    && error.kind == ProviderErrorKind::RateLimited
                    && attempt < self.max_attempts
            }
        }
    }

    /// Exponential backoff capped at `max_delay_ms`.
    pub fn delay_ms(&self, attempt: u32) -> u64 {
        let exponent = attempt.saturating_sub(1).min(16);
        self.base_delay_ms
            .saturating_mul(1u64 << exponent)
            .min(self.max_delay_ms)
    }

    /// Backoff honoring `Retry-After` when present.
    pub fn delay_ms_for(&self, attempt: u32, error: &ProviderErrorInfo) -> u64 {
        match error.retry_after_seconds {
            Some(seconds) => seconds.saturating_mul(1_000),
            None => self.delay_ms(attempt),
        }
    }
}
