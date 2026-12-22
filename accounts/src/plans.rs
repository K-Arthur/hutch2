//! Ruled product terms: plan prices, household caps and launch mechanics.

use serde::Serialize;

pub const TRIAL_DAYS: u64 = 30;
pub const RELAY_MONTHLY_CENTS: u64 = 900;
pub const RELAY_ANNUAL_CENTS: u64 = 9_000;
pub const STUDENT_MONTHLY_CENTS: u64 = 499;
pub const FOUNDER_LIFETIME_CENTS: u64 = 14_900;
pub const FOUNDER_CAP: u64 = 500;
pub const FOUNDER_GUARANTEE_YEARS: u64 = 3;
pub const SUPPORTER_MIN_CENTS: u64 = 300;
pub const SUPPORTER_MAX_CENTS: u64 = 500;
pub const REFERRAL_MAX_MONTHS_PER_YEAR: u32 = 6;
pub const MAX_DESKTOPS: usize = 3;
pub const MAX_PHONES: usize = 5;

pub const LAPSE_SENTENCE: &str = "When your subscription lapses, the relay stops. Every local feature, transcript and memory stays fully usable.";
pub const FREE_LAN_SENTENCE: &str = "The free home network and private network mode is never gated: your devices connect directly at home, with or without an account.";

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Plan {
    pub id: &'static str,
    pub name: &'static str,
    pub price_label: &'static str,
    pub amount_cents: u64,
    pub interval: &'static str,
    pub relay: bool,
    pub sync: bool,
    pub details: &'static str,
}

pub fn plans() -> Vec<Plan> {
    vec![
        Plan {
            id: "relay_monthly",
            name: "Relay + Sync monthly",
            price_label: "$9 a month",
            amount_cents: RELAY_MONTHLY_CENTS,
            interval: "month",
            relay: true,
            sync: true,
            details: "Household-inclusive: up to 3 desktops and 5 phones.",
        },
        Plan {
            id: "relay_annual",
            name: "Relay + Sync yearly",
            price_label: "$90 a year",
            amount_cents: RELAY_ANNUAL_CENTS,
            interval: "year",
            relay: true,
            sync: true,
            details: "Household-inclusive: up to 3 desktops and 5 phones.",
        },
        Plan {
            id: "student_monthly",
            name: "Student relay",
            price_label: "$4.99 a month",
            amount_cents: STUDENT_MONTHLY_CENTS,
            interval: "month",
            relay: true,
            sync: true,
            details: "Student relay at $4.99 a month, with annual re-verification.",
        },
        Plan {
            id: "founder_lifetime",
            name: "Founder lifetime relay",
            price_label: "$149 once",
            amount_cents: FOUNDER_LIFETIME_CENTS,
            interval: "one_time",
            relay: true,
            sync: false,
            details: "Relay only, capped at 500 buyers, minimum 3-year guarantee, pro-rata refund if the relay closes earlier.",
        },
        Plan {
            id: "supporter_monthly",
            name: "Supporter",
            price_label: "$3 to $5 a month",
            amount_cents: SUPPORTER_MIN_CENTS,
            interval: "month",
            relay: false,
            sync: false,
            details: "Voluntary Supporter tier from $3 to $5 a month with no features attached.",
        },
    ]
}

pub fn find_plan(id: &str) -> Option<Plan> {
    plans().into_iter().find(|plan| plan.id == id)
}

pub fn founder_slot_available(sold: u64, pending: u64) -> bool {
    sold.saturating_add(pending) < FOUNDER_CAP
}

pub fn supporter_amount(plan: &Plan, requested: Option<u64>) -> Result<u64, String> {
    if plan.id != "supporter_monthly" {
        return Ok(plan.amount_cents);
    }
    let amount = requested.unwrap_or(SUPPORTER_MIN_CENTS);
    if !(SUPPORTER_MIN_CENTS..=SUPPORTER_MAX_CENTS).contains(&amount) {
        return Err("The Supporter tier is between $3 and $5 a month.".to_string());
    }
    Ok(amount)
}

pub fn price_label(plan_id: Option<&str>) -> String {
    match plan_id.and_then(find_plan) {
        Some(plan) => plan.price_label.to_string(),
        None => "Free on your home network".to_string(),
    }
}
