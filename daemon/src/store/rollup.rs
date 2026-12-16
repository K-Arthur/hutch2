use std::collections::{BTreeMap, HashMap};

use crate::json::Json;

use super::cost::{Total, usd_to_pico};

pub fn run_total(records: &[Json], run_id: &str) -> Total {
    let mut total = Total::new();
    for record in records {
        if record.get("run_id").and_then(Json::as_str) != Some(run_id) {
            continue;
        }
        if record.get("type").and_then(Json::as_str) != Some("budget.tick") {
            continue;
        }
        let Some(cost) = record
            .get("payload")
            .and_then(|payload| payload.get("cost"))
        else {
            continue;
        };
        total = add_cost(total, cost);
    }
    total
}

pub fn add_cost(total: Total, cost: &Json) -> Total {
    total.added(
        entry_pico(cost),
        entry_priced(cost),
        entry_unpriced(cost),
        entry_available(cost),
    )
}

#[derive(Clone, Debug)]
pub struct Rollup {
    pub scope: &'static str,
    pub scope_id: String,
    pub total: Total,
    pub entries: Vec<Json>,
}

impl Rollup {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("scope", Json::string(self.scope)),
            ("scope_id", Json::string(&self.scope_id)),
            ("limit_usd", Json::Null),
            (
                "spent_usd",
                match self.total.spent_usd() {
                    Some(value) => Json::from(value),
                    None => Json::Null,
                },
            ),
            ("remaining_usd", Json::Null),
            ("priced_tokens", Json::from(self.total.priced_tokens)),
            ("unpriced_tokens", Json::from(self.total.unpriced_tokens)),
            (
                "pricing_available",
                Json::from(self.total.pricing_available()),
            ),
            ("entries", Json::Array(self.entries.clone())),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct RollupSet {
    pub runs: Vec<Rollup>,
    pub days: Vec<Rollup>,
    pub bots: Vec<Rollup>,
}

impl RollupSet {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            (
                "runs",
                Json::Array(self.runs.iter().map(Rollup::to_json).collect()),
            ),
            (
                "days",
                Json::Array(self.days.iter().map(Rollup::to_json).collect()),
            ),
            (
                "bots",
                Json::Array(self.bots.iter().map(Rollup::to_json).collect()),
            ),
        ])
    }
}

struct Builder {
    total: Total,
    entries: Vec<Json>,
}

impl Builder {
    fn new() -> Self {
        Self {
            total: Total::new(),
            entries: Vec::new(),
        }
    }

    fn add(&mut self, cost: &Json) {
        self.total = self.total.added(
            entry_pico(cost),
            entry_priced(cost),
            entry_unpriced(cost),
            entry_available(cost),
        );
        self.entries.push(entry_json(cost));
    }

    fn finish(self, scope: &'static str, scope_id: String) -> Rollup {
        Rollup {
            scope,
            scope_id,
            total: self.total,
            entries: self.entries,
        }
    }
}

pub fn rollups(records: &[Json]) -> RollupSet {
    let bot_by_run = bot_attribution(records);
    let mut runs: BTreeMap<String, Builder> = BTreeMap::new();
    for record in records {
        if record.get("type").and_then(Json::as_str) == Some("run.started")
            && let Some(run_id) = record.get("run_id").and_then(Json::as_str)
        {
            runs.entry(run_id.to_string()).or_insert_with(Builder::new);
        }
    }
    let mut days: BTreeMap<String, Builder> = BTreeMap::new();
    let mut bots: BTreeMap<String, Builder> = BTreeMap::new();
    for record in records {
        if record.get("type").and_then(Json::as_str) != Some("budget.tick") {
            continue;
        }
        let Some(cost) = record
            .get("payload")
            .and_then(|payload| payload.get("cost"))
        else {
            continue;
        };
        let run_id = record
            .get("run_id")
            .and_then(Json::as_str)
            .unwrap_or("unknown");
        let day = record
            .get("occurred_at")
            .and_then(Json::as_str)
            .map(day_of)
            .unwrap_or_else(|| "unknown".to_string());
        let bot = bot_by_run
            .get(run_id)
            .cloned()
            .unwrap_or_else(|| "unknown".to_string());
        runs.entry(run_id.to_string())
            .or_insert_with(Builder::new)
            .add(cost);
        days.entry(day).or_insert_with(Builder::new).add(cost);
        bots.entry(bot).or_insert_with(Builder::new).add(cost);
    }
    RollupSet {
        runs: finish_all(runs, "run"),
        days: finish_all(days, "day"),
        bots: finish_all(bots, "bot"),
    }
}

fn finish_all(map: BTreeMap<String, Builder>, scope: &'static str) -> Vec<Rollup> {
    map.into_iter()
        .map(|(id, builder)| builder.finish(scope, id))
        .collect()
}

pub fn bot_attribution(records: &[Json]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for record in records {
        if record.get("type").and_then(Json::as_str) != Some("run.started") {
            continue;
        }
        let Some(run_id) = record.get("run_id").and_then(Json::as_str) else {
            continue;
        };
        let Some(bot) = record
            .get("payload")
            .and_then(|payload| payload.get("bot_id"))
            .and_then(Json::as_str)
        else {
            continue;
        };
        map.insert(run_id.to_string(), bot.to_string());
    }
    for record in records {
        if record.get("type").and_then(Json::as_str) != Some("budget.tick") {
            continue;
        }
        let Some(run_id) = record.get("run_id").and_then(Json::as_str) else {
            continue;
        };
        let Some(bot) = record
            .get("payload")
            .and_then(|payload| payload.get("bot_id"))
            .and_then(Json::as_str)
        else {
            continue;
        };
        map.entry(run_id.to_string())
            .or_insert_with(|| bot.to_string());
    }
    map
}

pub(super) fn day_of(timestamp: &str) -> String {
    timestamp.get(0..10).unwrap_or(timestamp).to_string()
}

fn entry_pico(cost: &Json) -> i64 {
    cost.get("computed_usd")
        .and_then(Json::as_f64)
        .map(usd_to_pico)
        .unwrap_or(0)
}

fn entry_priced(cost: &Json) -> u64 {
    cost.get("priced_tokens")
        .and_then(Json::as_u64)
        .unwrap_or(0)
}

fn entry_unpriced(cost: &Json) -> u64 {
    cost.get("unpriced_tokens")
        .and_then(Json::as_u64)
        .unwrap_or(0)
}

fn entry_available(cost: &Json) -> bool {
    cost.get("pricing_available")
        .and_then(Json::as_bool)
        .unwrap_or(false)
}

fn entry_json(cost: &Json) -> Json {
    Json::object(vec![
        (
            "generation_id",
            Json::from(optional_string(cost, "generation_id")),
        ),
        (
            "serving_endpoint",
            Json::from(optional_string(cost, "serving_endpoint")),
        ),
        (
            "model",
            Json::string(cost.get("model").and_then(Json::as_str).unwrap_or("")),
        ),
        (
            "input_tokens",
            Json::from(cost.get("input_tokens").and_then(Json::as_u64).unwrap_or(0)),
        ),
        (
            "output_tokens",
            Json::from(
                cost.get("output_tokens")
                    .and_then(Json::as_u64)
                    .unwrap_or(0),
            ),
        ),
        (
            "cached_input_tokens",
            Json::from(
                cost.get("cached_input_tokens")
                    .and_then(Json::as_u64)
                    .unwrap_or(0),
            ),
        ),
        (
            "computed_usd",
            cost.get("computed_usd").cloned().unwrap_or(Json::Null),
        ),
        (
            "provider_cost_usd",
            cost.get("provider_cost_usd").cloned().unwrap_or(Json::Null),
        ),
        (
            "pricing_available",
            Json::from(
                cost.get("pricing_available")
                    .and_then(Json::as_bool)
                    .unwrap_or(false),
            ),
        ),
        (
            "reconciliation",
            Json::string(
                cost.get("reconciliation")
                    .and_then(Json::as_str)
                    .unwrap_or("unavailable"),
            ),
        ),
    ])
}

fn optional_string(value: &Json, key: &str) -> Option<String> {
    value.get(key).and_then(Json::as_str).map(str::to_string)
}
