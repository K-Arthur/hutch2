use hutch_policy::Caps;

use crate::store::Store;

use super::types::MaxPrice;

pub fn remaining_cap(caps: &Caps, store: &Store, day: &str) -> Result<Option<f64>, String> {
    let mut remaining = caps.per_run_usd;
    if let Some(day_cap) = caps.per_day_usd {
        let rollups = store.rollups().map_err(|error| error.to_string())?;
        let spent = rollups
            .days
            .iter()
            .find(|rollup| rollup.scope_id == day)
            .map(|rollup| rollup.total.spent_usd())
            .unwrap_or(Some(0.0));
        let Some(spent) = spent else {
            return Err(
                "the day spend is unknown; the per-day cap cannot bound a provider max_price"
                    .to_string(),
            );
        };
        let day_remaining = (day_cap - spent).max(0.0);
        remaining = Some(match remaining {
            Some(run) => run.min(day_remaining),
            None => day_remaining,
        });
    }
    Ok(remaining)
}

/// Remaining budget for one run under the applicable per-run and per-day caps.
/// Returns `None` when neither cap applies (unlimited). Unknown spend is not
/// treated as zero: it refuses the check so the caller can degrade plainly.
pub fn remaining_run_budget(
    caps: &Caps,
    store: &Store,
    run_id: &str,
    day: &str,
) -> Result<Option<f64>, String> {
    if caps.per_run_usd.is_none() && caps.per_day_usd.is_none() {
        return Ok(None);
    }
    let mut remaining: Option<f64> = None;
    if let Some(run_cap) = caps.per_run_usd {
        let records = store.records().map_err(|error| error.to_string())?;
        let total = crate::store::run_total(&records, run_id);
        let spent = if total.ticks == 0 {
            Some(0.0)
        } else {
            total.spent_usd()
        };
        let Some(spent) = spent else {
            return Err(
                "the run spend is unknown; remaining run budget cannot be established".to_string(),
            );
        };
        remaining = Some(min_remaining(remaining, (run_cap - spent).max(0.0)));
    }
    if let Some(day_cap) = caps.per_day_usd {
        let rollups = store.rollups().map_err(|error| error.to_string())?;
        let spent = rollups
            .days
            .iter()
            .find(|rollup| rollup.scope_id == day)
            .map(|rollup| {
                if rollup.total.ticks == 0 {
                    Some(0.0)
                } else {
                    rollup.total.spent_usd()
                }
            })
            .unwrap_or(Some(0.0));
        let Some(spent) = spent else {
            return Err(
                "the day spend is unknown; remaining run budget cannot be established".to_string(),
            );
        };
        remaining = Some(min_remaining(remaining, (day_cap - spent).max(0.0)));
    }
    Ok(remaining)
}

fn min_remaining(current: Option<f64>, value: f64) -> f64 {
    match current {
        Some(existing) => existing.min(value),
        None => value,
    }
}

pub fn clamp_max_price(
    max_price: &MaxPrice,
    remaining: Option<f64>,
    context_length: u32,
    max_output_tokens: u32,
) -> MaxPrice {
    let Some(cap) = remaining else {
        return max_price.clone();
    };
    let cap = cap.max(0.0);
    let prompt_cap = cap * 1_000_000.0 / f64::from(context_length.max(1));
    let completion_cap = cap * 1_000_000.0 / f64::from(max_output_tokens.max(1));
    MaxPrice {
        prompt: Some(narrow(max_price.prompt, prompt_cap)),
        completion: Some(narrow(max_price.completion, completion_cap)),
        request: Some(narrow(max_price.request, cap)),
    }
}

fn narrow(configured: Option<f64>, ceiling: f64) -> f64 {
    match configured {
        Some(value) => value.min(ceiling).max(0.0),
        None => ceiling.max(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_configured_ceiling_can_only_narrow_the_cap() {
        let max = MaxPrice {
            prompt: Some(2.0),
            completion: Some(3.0),
            request: Some(4.0),
        };
        let clamped = clamp_max_price(&max, Some(0.5), 1_000_000, 500_000);
        assert!(clamped.request.expect("request") <= 0.5);
        assert!(clamped.prompt.expect("prompt") <= 0.5);
        assert!(clamped.completion.expect("completion") <= 1.0);
        let unconfigured = MaxPrice {
            prompt: None,
            completion: None,
            request: None,
        };
        let clamped = clamp_max_price(&unconfigured, Some(0.5), 1_000_000, 500_000);
        assert_eq!(clamped.request, Some(0.5));
        let smaller = MaxPrice {
            prompt: Some(0.1),
            completion: Some(0.1),
            request: Some(0.1),
        };
        assert_eq!(
            clamp_max_price(&smaller, Some(0.5), 1, 1).request,
            Some(0.1)
        );
    }
}
