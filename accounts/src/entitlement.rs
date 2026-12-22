//! Entitlement computed from stored account state and the current clock.

use serde::Serialize;

use crate::plans;
use crate::store::Account;

#[derive(Clone, Debug, Serialize)]
pub struct DeviceView {
    pub device_id: String,
    pub kind: String,
    pub name: String,
    pub registered_at: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Household {
    pub desktops_used: usize,
    pub desktops_limit: usize,
    pub phones_used: usize,
    pub phones_limit: usize,
    pub devices: Vec<DeviceView>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Entitlement {
    pub active: bool,
    pub relay_enabled: bool,
    pub sync_enabled: bool,
    pub plan: Option<String>,
    pub plan_name: String,
    pub price_label: String,
    pub status: String,
    pub trial_ends_at: Option<u64>,
    pub student_verified_until: Option<u64>,
    pub current_period_end: Option<u64>,
    pub stopped_at: Option<u64>,
    pub stop_reason: Option<String>,
    pub founder: bool,
    pub founder_guarantee_until: Option<u64>,
    pub supporter: bool,
    pub household: Household,
}

pub fn device_views(account: &Account) -> Vec<DeviceView> {
    account
        .devices
        .iter()
        .map(|device| DeviceView {
            device_id: device.device_id.clone(),
            kind: device.kind.clone(),
            name: device.name.clone(),
            registered_at: device.registered_at,
        })
        .collect()
}

pub fn household(account: &Account) -> Household {
    let devices = device_views(account);
    Household {
        desktops_used: devices.iter().filter(|d| d.kind == "desktop").count(),
        desktops_limit: plans::MAX_DESKTOPS,
        phones_used: devices.iter().filter(|d| d.kind == "phone").count(),
        phones_limit: plans::MAX_PHONES,
        devices,
    }
}

pub fn compute(account: &Account, now: u64) -> Entitlement {
    let devices = device_views(account);
    let household = Household {
        desktops_used: devices.iter().filter(|d| d.kind == "desktop").count(),
        desktops_limit: plans::MAX_DESKTOPS,
        phones_used: devices.iter().filter(|d| d.kind == "phone").count(),
        phones_limit: plans::MAX_PHONES,
        devices,
    };
    let (active, relay, sync, status, stopped_at, reason) = feature_state(account, now);
    let plan_name = plan_name(account);
    Entitlement {
        active,
        relay_enabled: relay,
        sync_enabled: sync,
        plan: account.plan.clone(),
        plan_name,
        price_label: plans::price_label(account.plan.as_deref()),
        status: status.to_string(),
        trial_ends_at: account.trial_ends_at,
        student_verified_until: account.student_verified_until,
        current_period_end: account.current_period_end,
        stopped_at,
        stop_reason: reason,
        founder: account.founder,
        founder_guarantee_until: account.founder_guarantee_until,
        supporter: account.plan.as_deref() == Some("supporter_monthly"),
        household,
    }
}

fn plan_name(account: &Account) -> String {
    match account.plan.as_deref() {
        Some("trial") => "Relay + Sync trial".to_string(),
        Some("founder_lifetime") => "Founder lifetime relay".to_string(),
        Some("supporter_monthly") => "Supporter".to_string(),
        Some(id) => plans::find_plan(id)
            .map(|plan| plan.name.to_string())
            .unwrap_or_else(|| id.to_string()),
        None => "Relay + Sync".to_string(),
    }
}

fn feature_state(
    account: &Account,
    now: u64,
) -> (bool, bool, bool, &'static str, Option<u64>, Option<String>) {
    if let Some(state) = stopped_state(account) {
        return state;
    }
    if account.founder {
        return (true, true, false, "active", None, None);
    }
    if account.plan.as_deref() == Some("supporter_monthly") {
        return (
            false,
            false,
            false,
            "active",
            None,
            Some("supporter_no_features".to_string()),
        );
    }
    if let Some(state) = trial_state(account, now) {
        return state;
    }
    if let Some(state) = paid_state(account, now) {
        return state;
    }
    (
        false,
        false,
        false,
        "none",
        account.stopped_at,
        account.stop_reason.clone(),
    )
}

type State = (bool, bool, bool, &'static str, Option<u64>, Option<String>);

fn stopped_state(account: &Account) -> Option<State> {
    let stopped = account.stopped_at.or(Some(account.updated_at));
    match account.status.as_str() {
        "refunded" if account.refunded => Some((
            false,
            false,
            false,
            "refunded",
            stopped,
            Some("refunded".to_string()),
        )),
        "canceled" => Some((
            false,
            false,
            false,
            "canceled",
            stopped,
            Some("canceled".to_string()),
        )),
        "past_due" => Some((
            false,
            false,
            false,
            "past_due",
            stopped,
            Some("payment_failed".to_string()),
        )),
        _ if account.refunded => Some((
            false,
            false,
            false,
            "refunded",
            stopped,
            Some("refunded".to_string()),
        )),
        _ => None,
    }
}

fn trial_state(account: &Account, now: u64) -> Option<State> {
    let ends_at = account.trial_ends_at?;
    if account.plan.is_some() {
        return None;
    }
    if now < ends_at {
        return Some((true, true, true, "trialing", None, None));
    }
    Some((
        false,
        false,
        false,
        "trial_ended",
        Some(ends_at),
        Some("trial_ended".to_string()),
    ))
}

fn paid_state(account: &Account, now: u64) -> Option<State> {
    let plan_id = account.plan.as_deref()?;
    if plan_id == "supporter_monthly" {
        return None;
    }
    if plan_id == "student_monthly" {
        let verified_until = account.student_verified_until.unwrap_or(0);
        if now >= verified_until {
            return Some((
                false,
                false,
                false,
                "student_verification_required",
                Some(verified_until),
                Some("student_verification_lapsed".to_string()),
            ));
        }
    }
    let period_end = account.current_period_end.unwrap_or(0);
    if account.status == "active" && now < period_end {
        return Some((true, true, true, "active", None, None));
    }
    if account.status == "active" {
        return Some((
            false,
            false,
            false,
            "lapsed",
            Some(period_end),
            Some("lapsed".to_string()),
        ));
    }
    Some((
        false,
        false,
        false,
        "inactive",
        account.stopped_at.or(Some(account.updated_at)),
        Some("inactive".to_string()),
    ))
}
