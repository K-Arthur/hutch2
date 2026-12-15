use serde_json::{Value, json};

use super::records;

const PICO_PER_USD: f64 = 1_000_000_000_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostStatus {
    Known,
    Unknown,
    Missing,
}

impl CostStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Known => "known",
            Self::Unknown => "unknown",
            Self::Missing => "missing",
        }
    }
}

#[derive(Clone, Debug)]
pub struct CostSummary {
    pub status: CostStatus,
    pub amount_usd: Option<f64>,
    pub priced_tokens: u64,
    pub unpriced_tokens: u64,
    pub records: u64,
    pub text: String,
}

struct Accumulator {
    records: u64,
    all_priced: bool,
    pico: i64,
    priced_tokens: u64,
    unpriced_tokens: u64,
}

impl Accumulator {
    fn new() -> Self {
        Self {
            records: 0,
            all_priced: true,
            pico: 0,
            priced_tokens: 0,
            unpriced_tokens: 0,
        }
    }

    fn add(&mut self, cost: &Value) {
        self.records += 1;
        let available = cost.get("pricing_available").and_then(Value::as_bool) == Some(true);
        let computed = cost.get("computed_usd").and_then(Value::as_f64);
        let priced = cost
            .get("priced_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let unpriced = cost
            .get("unpriced_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        self.priced_tokens += priced;
        self.unpriced_tokens += unpriced;
        if available && computed.is_some() && unpriced == 0 {
            self.pico += usd_to_pico(computed.unwrap_or(0.0));
        } else {
            self.all_priced = false;
        }
    }

    fn finish(self) -> CostSummary {
        if self.records == 0 {
            return CostSummary {
                status: CostStatus::Missing,
                amount_usd: None,
                priced_tokens: self.priced_tokens,
                unpriced_tokens: self.unpriced_tokens,
                records: 0,
                text: "Not recorded — no cost record for this run yet (not zero)".to_string(),
            };
        }
        if !self.all_priced {
            return CostSummary {
                status: CostStatus::Unknown,
                amount_usd: None,
                priced_tokens: self.priced_tokens,
                unpriced_tokens: self.unpriced_tokens,
                records: self.records,
                text: format!(
                    "Unknown — {} unpriced token{} across {} cost record{}",
                    self.unpriced_tokens,
                    plural(self.unpriced_tokens),
                    self.records,
                    plural(self.records)
                ),
            };
        }
        let amount = pico_to_usd(self.pico);
        CostSummary {
            status: CostStatus::Known,
            amount_usd: Some(amount),
            priced_tokens: self.priced_tokens,
            unpriced_tokens: 0,
            records: self.records,
            text: format!(
                "${:.8} from {} cost record{}",
                amount,
                self.records,
                plural(self.records)
            ),
        }
    }
}

pub fn summarize(detail: &Value) -> CostSummary {
    let mut totals = Accumulator::new();
    for event in records::events(detail) {
        if event.get("type").and_then(Value::as_str) != Some("budget.tick") {
            continue;
        }
        if let Some(cost) = event.get("payload").and_then(|payload| payload.get("cost")) {
            totals.add(cost);
        }
    }
    totals.finish()
}

impl CostSummary {
    pub fn to_json(&self) -> Value {
        json!({
            "status": self.status.as_str(),
            "text": self.text,
            "amount_usd": self.amount_usd,
            "priced_tokens": self.priced_tokens,
            "unpriced_tokens": self.unpriced_tokens,
            "cost_records": self.records,
            "pricing_available": self.status == CostStatus::Known,
            "missing": self.status == CostStatus::Missing,
            "source": "budget.tick",
        })
    }
}

fn usd_to_pico(value: f64) -> i64 {
    (value * PICO_PER_USD).round() as i64
}

fn pico_to_usd(value: i64) -> f64 {
    value as f64 / PICO_PER_USD
}

fn plural(count: u64) -> &'static str {
    if count == 1 { "" } else { "s" }
}
