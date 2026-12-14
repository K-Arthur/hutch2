use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

const ACTION_CLASSES: [&str; 11] = [
    "read",
    "write",
    "send",
    "pay",
    "sign",
    "delete",
    "network",
    "execute",
    "install",
    "configure",
    "other",
];

const PROVIDER_GROUPING: &str = "serving_endpoint host (when a URL) or recorded endpoint label; fallback: provider field; fallback: unknown";

#[derive(Clone, Copy)]
struct Total {
    pico_usd: i64,
    priced_tokens: u64,
    unpriced_tokens: u64,
    ticks: u64,
    all_priced: bool,
    unpriced_records: u64,
}

impl Total {
    fn new() -> Self {
        Self {
            pico_usd: 0,
            priced_tokens: 0,
            unpriced_tokens: 0,
            ticks: 0,
            all_priced: true,
            unpriced_records: 0,
        }
    }

    fn add(&mut self, cost: &Value) {
        let pico = cost
            .get("computed_usd")
            .and_then(Value::as_f64)
            .map(usd_to_pico)
            .unwrap_or(0);
        let priced = cost
            .get("priced_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let unpriced = cost
            .get("unpriced_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let available = cost
            .get("pricing_available")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.pico_usd = self.pico_usd.saturating_add(pico);
        self.priced_tokens = self.priced_tokens.saturating_add(priced);
        self.unpriced_tokens = self.unpriced_tokens.saturating_add(unpriced);
        self.ticks += 1;
        self.all_priced &= available && unpriced == 0;
        if !available || unpriced > 0 {
            self.unpriced_records += 1;
        }
    }

    fn spent_usd(&self) -> Option<f64> {
        if self.ticks > 0 && self.all_priced {
            Some(pico_to_usd(self.pico_usd))
        } else {
            None
        }
    }

    fn to_json(self, scope: &str, scope_id: &str) -> Value {
        json!({
            "scope": scope,
            "scope_id": scope_id,
            "limit_usd": Value::Null,
            "spent_usd": self.spent_usd(),
            "remaining_usd": Value::Null,
            "priced_tokens": self.priced_tokens,
            "unpriced_tokens": self.unpriced_tokens,
            "pricing_available": self.ticks > 0 && self.all_priced,
            "cost_records": self.ticks,
            "unpriced_records": self.unpriced_records,
        })
    }
}

fn usd_to_pico(value: f64) -> i64 {
    (value * 1_000_000_000_000.0).round() as i64
}

fn pico_to_usd(value: i64) -> f64 {
    value as f64 / 1_000_000_000_000.0
}

struct Group {
    total: Total,
    extra: Map<String, Value>,
}

impl Group {
    fn new() -> Self {
        Self {
            total: Total::new(),
            extra: Map::new(),
        }
    }

    fn to_json(&self, scope: &str, scope_id: &str) -> Value {
        let mut object = match self.total.to_json(scope, scope_id) {
            Value::Object(object) => object,
            _ => Map::new(),
        };
        for (key, value) in &self.extra {
            object.insert(key.clone(), value.clone());
        }
        Value::Object(object)
    }
}

struct Aggregator<'a> {
    bot_by_run: BTreeMap<String, String>,
    run_meta: BTreeMap<String, &'a Value>,
    current_class: BTreeMap<String, String>,
    runs: BTreeMap<String, Group>,
    days: BTreeMap<String, Group>,
    bots: BTreeMap<String, Group>,
    providers: BTreeMap<String, Group>,
    provider_sources: BTreeMap<String, Vec<String>>,
    classes: BTreeMap<String, Total>,
    totals: Total,
}

pub fn aggregate_details(details: &[Value]) -> Value {
    let mut events: Vec<&Value> = Vec::new();
    let mut run_meta: BTreeMap<String, &Value> = BTreeMap::new();
    let mut bot_by_run: BTreeMap<String, String> = BTreeMap::new();
    for detail in details {
        if let Some(run) = detail.get("run")
            && let Some(id) = run.get("id").and_then(Value::as_str)
        {
            run_meta.insert(id.to_string(), run);
        }
        for event in detail
            .get("events")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[])
        {
            if event.get("type").and_then(Value::as_str) == Some("run.started")
                && let (Some(run_id), Some(bot)) = (
                    event.get("run_id").and_then(Value::as_str),
                    event
                        .get("payload")
                        .and_then(|payload| payload.get("bot_id"))
                        .and_then(Value::as_str),
                )
            {
                bot_by_run.insert(run_id.to_string(), bot.to_string());
            }
            events.push(event);
        }
    }
    events.sort_by_key(|event| event.get("store_seq").and_then(Value::as_u64).unwrap_or(0));
    let classes = ACTION_CLASSES
        .iter()
        .map(|class| (class.to_string(), Total::new()))
        .collect();
    let mut aggregator = Aggregator {
        bot_by_run,
        run_meta,
        current_class: BTreeMap::new(),
        runs: BTreeMap::new(),
        days: BTreeMap::new(),
        bots: BTreeMap::new(),
        providers: BTreeMap::new(),
        provider_sources: BTreeMap::new(),
        classes,
        totals: Total::new(),
    };
    for event in events {
        aggregator.apply(event);
    }
    aggregator.finish()
}

impl Aggregator<'_> {
    fn apply(&mut self, event: &Value) {
        let Some(run_id) = event.get("run_id").and_then(Value::as_str) else {
            return;
        };
        match event.get("type").and_then(Value::as_str) {
            Some("approval.requested") => {
                if let Some(class) = event
                    .get("payload")
                    .and_then(|payload| payload.get("action"))
                    .and_then(|action| action.get("class"))
                    .and_then(Value::as_str)
                    .filter(|class| ACTION_CLASSES.contains(class))
                {
                    self.current_class
                        .insert(run_id.to_string(), class.to_string());
                }
            }
            Some("budget.tick") => {
                if let Some(cost) = event
                    .get("payload")
                    .and_then(|payload| payload.get("cost"))
                    .filter(|cost| cost.is_object())
                {
                    self.add_cost(event, run_id, cost);
                }
            }
            _ => {}
        }
    }

    fn add_cost(&mut self, event: &Value, run_id: &str, cost: &Value) {
        self.totals.add(cost);
        self.add_run(run_id, cost);
        let day = event
            .get("occurred_at")
            .and_then(Value::as_str)
            .map(day_of)
            .unwrap_or_else(|| "unknown".to_string());
        self.days
            .entry(day)
            .or_insert_with(Group::new)
            .total
            .add(cost);
        let bot = self
            .bot_by_run
            .get(run_id)
            .cloned()
            .unwrap_or_else(|| "unknown".to_string());
        self.bots
            .entry(bot)
            .or_insert_with(Group::new)
            .total
            .add(cost);
        let provider = derive_provider(cost);
        let entry = self
            .providers
            .entry(provider.clone())
            .or_insert_with(Group::new);
        entry.total.add(cost);
        if let Some(raw) = cost.get("provider").and_then(Value::as_str)
            && !raw.is_empty()
        {
            let sources = self.provider_sources.entry(provider).or_default();
            if !sources.iter().any(|item| item == raw) {
                sources.push(raw.to_string());
            }
        }
        let class = self
            .current_class
            .get(run_id)
            .cloned()
            .unwrap_or_else(|| "other".to_string());
        self.classes
            .entry(class)
            .or_insert_with(Total::new)
            .add(cost);
    }

    fn add_run(&mut self, run_id: &str, cost: &Value) {
        let group = self.runs.entry(run_id.to_string()).or_insert_with(|| {
            let mut group = Group::new();
            if let Some(run) = self.run_meta.get(run_id) {
                for key in [
                    "prompt",
                    "model",
                    "provider",
                    "state",
                    "created_at",
                    "ended_at",
                    "bot_id",
                ] {
                    if let Some(value) = run.get(key) {
                        group.extra.insert(key.to_string(), value.clone());
                    }
                }
            }
            group
        });
        group.total.add(cost);
    }

    fn finish(self) -> Value {
        let runs = finish_groups(self.runs, "run");
        let days = finish_groups(self.days, "day");
        let bots = finish_groups(self.bots, "bot");
        let providers = finish_providers(self.providers, self.provider_sources);
        let mut action_classes = Map::new();
        for (class, total) in self.classes {
            action_classes.insert(class.clone(), total.to_json("action_class", &class));
        }
        json!({
            "available": true,
            "source": "transcript_store",
            "provider_grouping": PROVIDER_GROUPING,
            "totals": self.totals.to_json("total", "all"),
            "runs": runs,
            "days": days,
            "bots": bots,
            "providers": providers,
            "action_classes": Value::Object(action_classes),
        })
    }
}

fn finish_groups(groups: BTreeMap<String, Group>, scope: &str) -> Vec<Value> {
    groups
        .iter()
        .map(|(id, group)| group.to_json(scope, id))
        .collect()
}

fn finish_providers(
    groups: BTreeMap<String, Group>,
    mut sources: BTreeMap<String, Vec<String>>,
) -> Vec<Value> {
    groups
        .into_iter()
        .map(|(id, mut group)| {
            let raw = sources.remove(&id).unwrap_or_default();
            group
                .extra
                .insert("provider_fields".to_string(), json!(raw));
            group.to_json("provider", &id)
        })
        .collect()
}

pub fn derive_provider(cost: &Value) -> String {
    if let Some(endpoint) = cost
        .get("serving_endpoint")
        .and_then(Value::as_str)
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
    if let Some(provider) = cost
        .get("provider")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return provider.to_string();
    }
    "unknown".to_string()
}

fn day_of(timestamp: &str) -> String {
    timestamp.get(0..10).unwrap_or(timestamp).to_string()
}

#[cfg(test)]
#[path = "spend_tests.rs"]
mod tests;
