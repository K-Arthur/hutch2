use std::collections::BTreeMap;

use serde_json::Value;

use crate::model::{CapsView, RunDetail, RunSummary};

const PICO_PER_USD: f64 = 1_000_000_000_000.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpendAmount {
    pub known: bool,
    pub amount_usd: Option<f64>,
    pub unknown: bool,
    pub missing: bool,
    pub records: usize,
    pub unpriced_records: usize,
    pub priced_tokens: u64,
    pub unpriced_tokens: u64,
}

impl SpendAmount {
    pub fn label(&self) -> String {
        if self.unknown {
            return "unknown".to_string();
        }
        if self.missing || self.records == 0 {
            return "not recorded".to_string();
        }
        match self.amount_usd {
            Some(amount) if self.known => format_usd(amount),
            _ => "unknown".to_string(),
        }
    }

    pub fn has_unknown(&self) -> bool {
        self.unknown || !self.known
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunSpend {
    pub run_id: String,
    pub bot_id: String,
    pub prompt: String,
    pub state: String,
    pub terminal: bool,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub spend: SpendAmount,
    pub loaded: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpendView {
    pub today: SpendAmount,
    pub runs: Vec<RunSpend>,
    pub private_runs: Vec<RunSpend>,
    pub unpriced_runs: usize,
    pub missing_today_details: usize,
    pub day_cap_usd: Option<f64>,
    pub per_run_cap_usd: Option<f64>,
    pub class_caps: Vec<(String, f64)>,
    pub caps_available: bool,
    pub caps_reason: Option<String>,
}

struct Accumulator {
    records: usize,
    pico: i64,
    unknown: bool,
    unpriced_records: usize,
    priced_tokens: u64,
    unpriced_tokens: u64,
}

impl Accumulator {
    fn new() -> Self {
        Self {
            records: 0,
            pico: 0,
            unknown: false,
            unpriced_records: 0,
            priced_tokens: 0,
            unpriced_tokens: 0,
        }
    }

    fn add(&mut self, cost: &Value) {
        self.records += 1;
        let available = cost
            .get("pricing_available")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let computed = cost.get("computed_usd").and_then(Value::as_f64);
        let priced = cost
            .get("priced_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let unpriced = cost
            .get("unpriced_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        self.priced_tokens = self.priced_tokens.saturating_add(priced);
        self.unpriced_tokens = self.unpriced_tokens.saturating_add(unpriced);
        if available && computed.is_some() && unpriced == 0 {
            self.pico = self
                .pico
                .saturating_add((computed.unwrap_or(0.0) * PICO_PER_USD).round() as i64);
        } else {
            self.unknown = true;
            self.unpriced_records += 1;
        }
    }

    fn finish(self) -> SpendAmount {
        if self.records == 0 {
            return SpendAmount {
                known: false,
                amount_usd: None,
                unknown: false,
                missing: true,
                records: 0,
                unpriced_records: 0,
                priced_tokens: self.priced_tokens,
                unpriced_tokens: self.unpriced_tokens,
            };
        }
        let known = !self.unknown;
        SpendAmount {
            known,
            amount_usd: known.then(|| self.pico as f64 / PICO_PER_USD),
            unknown: !known,
            missing: false,
            records: self.records,
            unpriced_records: self.unpriced_records,
            priced_tokens: self.priced_tokens,
            unpriced_tokens: self.unpriced_tokens,
        }
    }
}

pub fn tick_cost(event: &Value) -> Option<&Value> {
    if event.get("type").and_then(Value::as_str) != Some("budget.tick") {
        return None;
    }
    event.get("payload").and_then(|payload| payload.get("cost"))
}

pub fn run_spend(detail: &RunDetail) -> SpendAmount {
    let mut acc = Accumulator::new();
    for event in &detail.events {
        if let Some(cost) = tick_cost(event) {
            acc.add(cost);
        }
    }
    acc.finish()
}

pub fn compute_spend(
    runs: &[RunSummary],
    details: &BTreeMap<String, RunDetail>,
    caps: Option<&CapsView>,
    today: &str,
) -> SpendView {
    let mut today_acc = Accumulator::new();
    let mut missing_today_details = 0usize;
    let mut rows = Vec::new();
    for run in runs {
        rows.push(spend_for_run(
            run,
            details.get(&run.id),
            today,
            &mut today_acc,
            &mut missing_today_details,
        ));
    }
    let mut today_spend = today_acc.finish();
    if missing_today_details > 0 {
        today_spend.unknown = true;
        today_spend.known = false;
    }
    let unpriced_runs = rows.iter().filter(|row| row.spend.has_unknown()).count();
    let fields = caps_fields(caps);
    SpendView {
        today: today_spend,
        runs: rows,
        private_runs: Vec::new(),
        unpriced_runs,
        missing_today_details,
        day_cap_usd: fields.day_cap,
        per_run_cap_usd: fields.per_run_cap,
        class_caps: fields.class_caps,
        caps_available: fields.available,
        caps_reason: fields.reason,
    }
}

fn spend_for_run(
    run: &RunSummary,
    detail: Option<&RunDetail>,
    today: &str,
    today_acc: &mut Accumulator,
    missing_today_details: &mut usize,
) -> RunSpend {
    let day_run = is_day_run(run, today);
    let spend = match detail {
        Some(detail) => {
            if day_run {
                add_today_ticks(detail, today, today_acc);
            }
            run_spend(detail)
        }
        None => {
            if day_run {
                *missing_today_details += 1;
            }
            SpendAmount {
                unknown: true,
                missing: false,
                ..SpendAmount::default()
            }
        }
    };
    RunSpend {
        run_id: run.id.clone(),
        bot_id: run.bot_id.clone(),
        prompt: run.prompt.clone(),
        state: run.state.clone(),
        terminal: run.terminal,
        model: run.model.clone(),
        provider: run.provider.clone(),
        spend,
        loaded: detail.is_some(),
    }
}

fn is_day_run(run: &RunSummary, today: &str) -> bool {
    run.created_at.starts_with(today)
        || run
            .started_at
            .as_deref()
            .is_some_and(|value| value.starts_with(today))
        || run
            .ended_at
            .as_deref()
            .is_some_and(|value| value.starts_with(today))
}

fn add_today_ticks(detail: &RunDetail, today: &str, acc: &mut Accumulator) {
    for event in &detail.events {
        if event
            .get("occurred_at")
            .and_then(Value::as_str)
            .is_some_and(|value| value.starts_with(today))
            && let Some(cost) = tick_cost(event)
        {
            acc.add(cost);
        }
    }
}

struct CapsFields {
    available: bool,
    reason: Option<String>,
    day_cap: Option<f64>,
    per_run_cap: Option<f64>,
    class_caps: Vec<(String, f64)>,
}

fn caps_fields(caps: Option<&CapsView>) -> CapsFields {
    match caps {
        Some(view) if view.available => {
            let classes = view
                .caps
                .per_action_class_usd
                .iter()
                .map(|(name, amount)| (name.clone(), *amount))
                .collect();
            CapsFields {
                available: true,
                reason: None,
                day_cap: view.caps.per_day_usd,
                per_run_cap: view.caps.per_run_usd,
                class_caps: classes,
            }
        }
        Some(view) => CapsFields {
            available: false,
            reason: view
                .unavailable_reason
                .clone()
                .or_else(|| Some("caps unavailable".to_string())),
            day_cap: None,
            per_run_cap: None,
            class_caps: Vec::new(),
        },
        None => CapsFields {
            available: false,
            reason: Some("caps have not been read from the channel".to_string()),
            day_cap: None,
            per_run_cap: None,
            class_caps: Vec::new(),
        },
    }
}

pub fn format_usd(amount: f64) -> String {
    if amount == 0.0 {
        "$0.00".to_string()
    } else if amount.abs() >= 0.01 {
        format!("${amount:.2}")
    } else if amount.abs() >= 0.0001 {
        format!("${amount:.4}")
    } else {
        format!("${amount:.6}")
    }
}

pub fn format_cap(cap: Option<f64>) -> String {
    match cap {
        Some(amount) => format_usd(amount),
        None => "not set".to_string(),
    }
}

mod store;

pub use store::compute_spend_with_store;

#[cfg(test)]
mod tests;
