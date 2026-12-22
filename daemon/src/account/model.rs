//! Typed views of the account entitlement returned by the accounts service.

use crate::json::Json;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceView {
    pub device_id: String,
    pub kind: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Household {
    pub desktops_used: usize,
    pub desktops_limit: usize,
    pub phones_used: usize,
    pub phones_limit: usize,
    pub devices: Vec<DeviceView>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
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
    pub supporter: bool,
    pub household: Household,
}

impl Entitlement {
    pub fn parse(value: &Json) -> Result<Self, String> {
        let object = value
            .as_object()
            .ok_or_else(|| "the entitlement is not an object".to_string())?;
        let _ = object;
        let household_value = value
            .get("household")
            .ok_or_else(|| "the entitlement has no household".to_string())?;
        let devices = household_value
            .get("devices")
            .and_then(Json::as_array)
            .map(parse_devices)
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            active: flag(value, "active")?,
            relay_enabled: flag(value, "relay_enabled")?,
            sync_enabled: flag(value, "sync_enabled")?,
            plan: string_opt(value, "plan"),
            plan_name: string_or(value, "plan_name", "Relay + Sync"),
            price_label: string_or(value, "price_label", "Free on your home network"),
            status: string_or(value, "status", "none"),
            trial_ends_at: u64_opt(value, "trial_ends_at"),
            student_verified_until: u64_opt(value, "student_verified_until"),
            current_period_end: u64_opt(value, "current_period_end"),
            stopped_at: u64_opt(value, "stopped_at"),
            stop_reason: string_opt(value, "stop_reason"),
            founder: value
                .get("founder")
                .and_then(Json::as_bool)
                .unwrap_or(false),
            supporter: value
                .get("supporter")
                .and_then(Json::as_bool)
                .unwrap_or(false),
            household: Household {
                desktops_used: count(household_value, "desktops_used"),
                desktops_limit: count(household_value, "desktops_limit"),
                phones_used: count(household_value, "phones_used"),
                phones_limit: count(household_value, "phones_limit"),
                devices,
            },
        })
    }

    pub fn to_json(&self) -> Json {
        let devices = self
            .household
            .devices
            .iter()
            .map(|device| {
                Json::object(vec![
                    ("device_id", Json::string(&device.device_id)),
                    ("kind", Json::string(&device.kind)),
                    ("name", Json::string(&device.name)),
                ])
            })
            .collect();
        Json::object(vec![
            ("active", Json::Bool(self.active)),
            ("relay_enabled", Json::Bool(self.relay_enabled)),
            ("sync_enabled", Json::Bool(self.sync_enabled)),
            ("plan", self.plan.clone().into()),
            ("plan_name", Json::string(&self.plan_name)),
            ("price_label", Json::string(&self.price_label)),
            ("status", Json::string(&self.status)),
            ("trial_ends_at", self.trial_ends_at.into()),
            ("student_verified_until", self.student_verified_until.into()),
            ("current_period_end", self.current_period_end.into()),
            ("stopped_at", self.stopped_at.into()),
            ("stop_reason", self.stop_reason.clone().into()),
            ("founder", Json::Bool(self.founder)),
            ("supporter", Json::Bool(self.supporter)),
            (
                "household",
                Json::object(vec![
                    ("desktops_used", Json::from(self.household.desktops_used)),
                    ("desktops_limit", Json::from(self.household.desktops_limit)),
                    ("phones_used", Json::from(self.household.phones_used)),
                    ("phones_limit", Json::from(self.household.phones_limit)),
                    ("devices", Json::Array(devices)),
                ]),
            ),
        ])
    }
}

fn parse_devices(items: &[Json]) -> Result<Vec<DeviceView>, String> {
    items
        .iter()
        .map(|item| {
            Ok(DeviceView {
                device_id: string_or(item, "device_id", ""),
                kind: string_or(item, "kind", "phone"),
                name: string_or(item, "name", "Device"),
            })
        })
        .collect()
}

fn flag(value: &Json, key: &str) -> Result<bool, String> {
    value
        .get(key)
        .and_then(Json::as_bool)
        .ok_or_else(|| format!("the entitlement has no {key} flag"))
}

fn string_opt(value: &Json, key: &str) -> Option<String> {
    value.get(key).and_then(Json::as_str).map(str::to_string)
}

fn string_or(value: &Json, key: &str, default: &str) -> String {
    string_opt(value, key).unwrap_or_else(|| default.to_string())
}

fn u64_opt(value: &Json, key: &str) -> Option<u64> {
    value.get(key).and_then(Json::as_u64)
}

fn count(value: &Json, key: &str) -> usize {
    value
        .get(key)
        .and_then(Json::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0)
}
