use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::model::{CapsView, RunDetail, RunSummary};

use super::{Accumulator, RunSpend, SpendAmount, SpendView, compute_spend};

pub fn compute_spend_with_store(
    runs: &[RunSummary],
    details: &BTreeMap<String, RunDetail>,
    caps: Option<&CapsView>,
    today: &str,
    store_records: &[Value],
) -> SpendView {
    let mut view = compute_spend(runs, details, caps, today);
    let known: BTreeSet<&str> = runs.iter().map(|run| run.id.as_str()).collect();
    let (private_rows, today_acc, today_saw) = collect_private_ticks(store_records, &known, today);
    for (run_id, (bot_id, acc)) in private_rows {
        view.private_runs.push(RunSpend {
            run_id,
            bot_id,
            prompt: "private · not saved".to_string(),
            state: "cost only".to_string(),
            terminal: true,
            model: None,
            provider: None,
            spend: acc.finish(),
            loaded: true,
        });
    }
    if today_saw {
        view.today = merge_today(view.today, today_acc.finish());
        view.unpriced_runs += view
            .private_runs
            .iter()
            .filter(|row| row.spend.has_unknown())
            .count();
    }
    view
}

type PrivateRows = BTreeMap<String, (String, Accumulator)>;

fn collect_private_ticks(
    records: &[Value],
    known: &BTreeSet<&str>,
    today: &str,
) -> (PrivateRows, Accumulator, bool) {
    let mut rows: PrivateRows = BTreeMap::new();
    let mut today_acc = Accumulator::new();
    let mut today_saw = false;
    for record in records {
        if record.get("type").and_then(Value::as_str) != Some("budget.tick") {
            continue;
        }
        let Some(run_id) = record.get("run_id").and_then(Value::as_str) else {
            continue;
        };
        if known.contains(run_id) {
            continue;
        }
        let Some(cost) = record.pointer("/payload/cost") else {
            continue;
        };
        let bot = record
            .pointer("/payload/bot_id")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        rows.entry(run_id.to_string())
            .or_insert_with(|| (bot, Accumulator::new()))
            .1
            .add(cost);
        if record
            .get("occurred_at")
            .and_then(Value::as_str)
            .is_some_and(|value| value.starts_with(today))
        {
            today_saw = true;
            today_acc.add(cost);
        }
    }
    (rows, today_acc, today_saw)
}

fn merge_today(base: SpendAmount, extra: SpendAmount) -> SpendAmount {
    if base.records == 0 {
        return extra;
    }
    let unknown = base.has_unknown() || extra.has_unknown();
    let records = base.records + extra.records;
    let priced_tokens = base.priced_tokens + extra.priced_tokens;
    let unpriced_tokens = base.unpriced_tokens + extra.unpriced_tokens;
    let unpriced_records = base.unpriced_records + extra.unpriced_records;
    if unknown {
        return SpendAmount {
            known: false,
            amount_usd: None,
            unknown: true,
            missing: false,
            records,
            unpriced_records,
            priced_tokens,
            unpriced_tokens,
        };
    }
    let total = base.amount_usd.unwrap_or(0.0) + extra.amount_usd.unwrap_or(0.0);
    SpendAmount {
        known: true,
        amount_usd: Some(total),
        unknown: false,
        missing: false,
        records,
        unpriced_records,
        priced_tokens,
        unpriced_tokens,
    }
}
