use serde_json::Value;

use crate::work::routines::store::str_at;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DigestView {
    pub digest_id: String,
    pub scheduled_for: String,
    pub scheduled_for_local: String,
    pub timezone: String,
    pub generated_at: String,
    pub skipped_occurrences: u64,
    pub runs: usize,
    pub parked: usize,
    pub failed_or_interrupted: usize,
    pub spend_known: bool,
    pub spend_amount_usd: Option<f64>,
    pub unknown_runs: Vec<String>,
    pub summary: String,
}

impl DigestView {
    pub fn spend_label(&self) -> String {
        if self.spend_known {
            match self.spend_amount_usd {
                Some(amount) => format!("${amount:.4}"),
                None => "unknown".to_string(),
            }
        } else {
            "unknown".to_string()
        }
    }
}

pub fn parse_digest(value: &Value) -> Result<DigestView, String> {
    if !value.is_object() {
        return Err("digest response is not an object".to_string());
    }
    let digest_id = str_at(value, "digest_id")
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| "digest has no digest_id".to_string())?;
    let runs = array_len(value.get("runs"));
    let parked = array_len(value.get("parked"));
    let failed = array_len(value.get("failed_or_interrupted"));
    let spend = value.get("spend");
    let spend_known = spend
        .and_then(|item| item.get("known"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let spend_amount_usd = spend
        .and_then(|item| item.get("amount_usd"))
        .and_then(Value::as_f64);
    let unknown_runs = spend
        .and_then(|item| item.get("unknown_runs"))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let summary = format!(
        "{} {runs} runs · {parked} parked · {failed} failed or interrupted · spend {}",
        digest_id,
        if spend_known {
            spend_amount_usd
                .map(|amount| format!("${amount:.4}"))
                .unwrap_or_else(|| "unknown".to_string())
        } else {
            "unknown".to_string()
        }
    );
    Ok(DigestView {
        digest_id: digest_id.to_string(),
        scheduled_for: text(value, "scheduled_for"),
        scheduled_for_local: text(value, "scheduled_for_local"),
        timezone: text(value, "timezone"),
        generated_at: text(value, "generated_at"),
        skipped_occurrences: value
            .get("skipped_occurrences")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        runs,
        parked,
        failed_or_interrupted: failed,
        spend_known,
        spend_amount_usd,
        unknown_runs,
        summary,
    })
}

fn array_len(value: Option<&Value>) -> usize {
    value.and_then(Value::as_array).map(Vec::len).unwrap_or(0)
}

fn text(value: &Value, key: &str) -> String {
    str_at(value, key).unwrap_or_default().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_keeps_unknown_spend_unknown_and_counts_records() {
        let value = serde_json::json!({
            "digest_id": "digest:2026-12-16T14:00:00Z",
            "scheduled_for": "2026-12-16T14:00:00Z",
            "scheduled_for_local": "2026-12-16T07:00:00",
            "timezone": "America/Vancouver",
            "generated_at": "2026-12-16T14:00:00Z",
            "skipped_occurrences": 2,
            "runs": [{"run_id": "run-1"}],
            "parked": [{"approval_id": "a-1"}],
            "failed_or_interrupted": [],
            "spend": {"known": false, "amount_usd": null, "unknown_runs": ["run-1"]}
        });
        let view = parse_digest(&value).expect("digest");
        assert_eq!(view.runs, 1);
        assert_eq!(view.parked, 1);
        assert_eq!(view.spend_label(), "unknown");
        assert_eq!(view.unknown_runs, vec!["run-1"]);
        assert!(view.summary.contains("digest:2026-12-16T14:00:00Z"));
        assert!(parse_digest(&serde_json::json!({"runs": []})).is_err());
    }
}
