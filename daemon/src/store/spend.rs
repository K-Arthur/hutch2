//! Shared spend aggregation over the append-only store's budget ticks.
//! Caps, the morning digest and the channel rollup route read the same
//! `Total` arithmetic and attribution so their figures cannot drift.

use std::collections::{BTreeMap, HashMap, HashSet};

use hutch_policy::ActionClass;

use crate::json::Json;

use super::cost::Total;
use super::rollup::{add_cost, bot_attribution, day_of};

pub const PROVIDER_GROUPING: &str = "serving_endpoint host (when a URL) or recorded endpoint label; fallback: provider field; fallback: unknown";

#[derive(Clone, Debug)]
pub struct SpendGroup {
    pub scope: &'static str,
    pub scope_id: String,
    pub total: Total,
}

#[derive(Clone, Debug)]
pub struct ProviderSpend {
    pub scope_id: String,
    pub total: Total,
    pub provider_fields: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct SpendAggregation {
    pub total: Total,
    pub runs: Vec<SpendGroup>,
    pub days: Vec<SpendGroup>,
    pub bots: Vec<SpendGroup>,
    pub providers: Vec<ProviderSpend>,
    pub action_classes: BTreeMap<ActionClass, Total>,
    run_totals: BTreeMap<String, Total>,
    day_totals: BTreeMap<String, Total>,
}

impl SpendAggregation {
    pub fn run_total(&self, run_id: &str) -> Total {
        self.run_totals
            .get(run_id)
            .copied()
            .unwrap_or_else(Total::new)
    }

    pub fn day_total(&self, day: &str) -> Total {
        self.day_totals.get(day).copied().unwrap_or_else(Total::new)
    }
}

#[derive(Clone)]
struct Collector {
    total: Total,
    public_ids: HashSet<String>,
    bot_by_run: HashMap<String, String>,
    current_class: HashMap<String, ActionClass>,
    runs: BTreeMap<String, Total>,
    days: BTreeMap<String, Total>,
    bots: BTreeMap<String, Total>,
    providers: BTreeMap<String, ProviderSpend>,
    classes: BTreeMap<ActionClass, Total>,
}

impl Collector {
    fn empty() -> Self {
        let classes = ActionClass::ALL
            .into_iter()
            .map(|class| (class, Total::new()))
            .collect();
        Self {
            total: Total::new(),
            public_ids: HashSet::new(),
            bot_by_run: HashMap::new(),
            current_class: HashMap::new(),
            runs: BTreeMap::new(),
            days: BTreeMap::new(),
            bots: BTreeMap::new(),
            providers: BTreeMap::new(),
            classes,
        }
    }

    fn new(records: &[Json]) -> Self {
        let public_ids = records
            .iter()
            .filter(|record| text(record, "type") == Some("run.started"))
            .filter_map(|record| text(record, "run_id").map(str::to_string))
            .collect();
        Self {
            public_ids,
            bot_by_run: bot_attribution(records),
            ..Self::empty()
        }
    }

    fn observe(&mut self, record: &Json) {
        match text(record, "type") {
            Some("run.started") => self.observe_run_started(record),
            Some("budget.tick") => self.remember_tick_bot(record),
            _ => {}
        }
        self.apply(record);
    }

    fn observe_run_started(&mut self, record: &Json) {
        let Some(run_id) = text(record, "run_id") else {
            return;
        };
        self.public_ids.insert(run_id.to_string());
        if let Some(bot) = payload_text(record, "bot_id") {
            self.bot_by_run.insert(run_id.to_string(), bot.to_string());
        }
    }

    fn remember_tick_bot(&mut self, record: &Json) {
        let (Some(run_id), Some(bot)) = (text(record, "run_id"), payload_text(record, "bot_id"))
        else {
            return;
        };
        self.bot_by_run
            .entry(run_id.to_string())
            .or_insert_with(|| bot.to_string());
    }

    fn apply(&mut self, record: &Json) {
        match text(record, "type") {
            Some("approval.requested") => track_class(record, &mut self.current_class),
            Some("budget.tick") => self.apply_tick(record),
            _ => {}
        }
    }

    fn apply_tick(&mut self, record: &Json) {
        let Some(cost) = record
            .get("payload")
            .and_then(|payload| payload.get("cost"))
        else {
            return;
        };
        let run_id = text(record, "run_id").unwrap_or("unknown");
        let day = text(record, "occurred_at")
            .map(day_of)
            .unwrap_or_else(|| "unknown".to_string());
        let bot = self
            .bot_by_run
            .get(run_id)
            .cloned()
            .unwrap_or_else(|| "unknown".to_string());
        let class = self
            .current_class
            .get(run_id)
            .copied()
            .unwrap_or(ActionClass::Other);
        let provider = derive_provider(cost);
        self.total = add_cost(self.total, cost);
        bump(&mut self.runs, run_id, cost);
        bump(&mut self.days, &day, cost);
        bump(&mut self.bots, &bot, cost);
        self.bump_provider(&provider, cost);
        bump_class(&mut self.classes, class, cost);
    }

    fn bump_provider(&mut self, provider: &str, cost: &Json) {
        let entry = self
            .providers
            .entry(provider.to_string())
            .or_insert_with(|| ProviderSpend {
                scope_id: provider.to_string(),
                total: Total::new(),
                provider_fields: Vec::new(),
            });
        entry.total = add_cost(entry.total, cost);
        if let Some(raw) = text(cost, "provider")
            && !raw.is_empty()
            && !entry.provider_fields.iter().any(|item| item == raw)
        {
            entry.provider_fields.push(raw.to_string());
        }
    }

    fn finish(self) -> SpendAggregation {
        let runs = self
            .runs
            .iter()
            .filter(|entry| self.public_ids.contains(entry.0))
            .map(|(id, total)| SpendGroup {
                scope: "run",
                scope_id: id.clone(),
                total: *total,
            })
            .collect();
        let providers = self.providers.into_values().collect();
        SpendAggregation {
            total: self.total,
            runs,
            days: groups("day", &self.days),
            bots: groups("bot", &self.bots),
            providers,
            action_classes: self.classes,
            run_totals: self.runs,
            day_totals: self.days,
        }
    }
}

pub fn aggregate_spend(records: &[Json]) -> SpendAggregation {
    let mut collector = Collector::new(records);
    for record in records {
        collector.apply(record);
    }
    collector.finish()
}

/// Maintained spend aggregation updated on the store append path. `snapshot`
/// clones only the answer-sized buckets, never the transcript.
pub(crate) struct SpendIndex {
    collector: Collector,
}

impl SpendIndex {
    pub(crate) fn new() -> Self {
        Self {
            collector: Collector::empty(),
        }
    }

    pub(crate) fn observe(&mut self, record: &Json) {
        self.collector.observe(record);
    }

    pub(crate) fn snapshot(&self) -> SpendAggregation {
        self.collector.clone().finish()
    }
}

pub fn derive_provider(cost: &Json) -> String {
    if let Some(endpoint) = text(cost, "serving_endpoint")
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if let Some((_, rest)) = endpoint.split_once("://") {
            let host = rest
                .split(['/', '?', '#'])
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if !host.is_empty() {
                return host;
            }
        }
        return endpoint.to_string();
    }
    if let Some(provider) = text(cost, "provider")
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return provider.to_string();
    }
    "unknown".to_string()
}

fn groups(scope: &'static str, source: &BTreeMap<String, Total>) -> Vec<SpendGroup> {
    source
        .iter()
        .map(|(id, total)| SpendGroup {
            scope,
            scope_id: id.clone(),
            total: *total,
        })
        .collect()
}

fn bump(map: &mut BTreeMap<String, Total>, key: &str, cost: &Json) {
    let current = map.get(key).copied().unwrap_or_else(Total::new);
    map.insert(key.to_string(), add_cost(current, cost));
}

fn bump_class(classes: &mut BTreeMap<ActionClass, Total>, class: ActionClass, cost: &Json) {
    let current = classes.get(&class).copied().unwrap_or_else(Total::new);
    classes.insert(class, add_cost(current, cost));
}

fn track_class(record: &Json, current: &mut HashMap<String, ActionClass>) {
    let Some(run_id) = text(record, "run_id") else {
        return;
    };
    let Some(class) = record
        .get("payload")
        .and_then(|payload| payload.get("action"))
        .and_then(|action| action.get("class"))
        .and_then(Json::as_str)
        .and_then(ActionClass::parse)
    else {
        return;
    };
    current.insert(run_id.to_string(), class);
}

fn text<'a>(value: &'a Json, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Json::as_str)
}

fn payload_text<'a>(record: &'a Json, key: &str) -> Option<&'a str> {
    record
        .get("payload")
        .and_then(|payload| payload.get(key))
        .and_then(Json::as_str)
}
