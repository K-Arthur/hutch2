use serde_json::Value;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CostSummary {
    total: f64,
    saw: bool,
    unknown: bool,
}

impl CostSummary {
    pub(crate) fn note_record(&mut self, record: &Value) {
        if record.get("type").and_then(Value::as_str) != Some("budget.tick") {
            return;
        }
        let Some(cost) = record.pointer("/payload/cost") else {
            return;
        };
        self.saw = true;
        if self.unknown {
            return;
        }
        let priced = cost
            .get("pricing_available")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let unpriced = cost
            .get("unpriced_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if !priced || unpriced > 0 {
            self.unknown = true;
            return;
        }
        match cost.get("computed_usd").and_then(Value::as_f64) {
            Some(amount) => self.total += amount,
            None => self.unknown = true,
        }
    }

    pub(crate) fn value(&self) -> Option<f64> {
        if self.unknown || !self.saw {
            None
        } else {
            Some(self.total)
        }
    }
}
