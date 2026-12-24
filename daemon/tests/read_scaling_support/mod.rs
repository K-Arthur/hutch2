#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::time::Instant;

use hutch_daemon::json::Json;
use hutch_daemon::store::payload;
use hutch_daemon::store::{
    CostInput, EventType, Reconciliation, RecordDraft, RunStart, Source, Store, UnitPrices,
};

pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        // The clock alone is not unique across parallel tests.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "hutch-read-scaling-{name}-{}-{nanos}-{sequence}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp dir");
        Self { path }
    }

    pub fn transcript(&self) -> PathBuf {
        self.path.join("transcript").join("events.jsonl")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

pub fn start(store: &Store, run_id: &str, session: Option<&str>) {
    store
        .start_run(RunStart {
            run_id: run_id.to_string(),
            session_id: session.map(str::to_string),
            prompt: "read scaling".to_string(),
            bot_id: "alpha".to_string(),
            backend: "zeroclaw".to_string(),
            provider: "provider".to_string(),
            model: "model".to_string(),
            routing_chain: Vec::new(),
            routing_index: 0,
            turn: 1,
            occurred_at: "2026-12-18T00:00:00Z".to_string(),
        })
        .expect("start run");
}

pub fn tick(store: &Store, run_id: &str, cost_id: &str, priced: f64) {
    let cost = CostInput {
        cost_id: cost_id.to_string(),
        generation_id: None,
        serving_endpoint: Some("endpoint".to_string()),
        model: "model".to_string(),
        provider: "provider".to_string(),
        input_tokens: 10,
        output_tokens: 5,
        cached_input_tokens: 0,
        cache_write_input_tokens: 0,
        cache_write_rate_per_token: None,
        total_tokens: 15,
        unit_prices: Some(UnitPrices {
            prompt: priced,
            completion: priced,
            cache_read: 0.0,
        }),
        provider_cost_usd: None,
        reconciliation: Reconciliation::Unavailable,
    };
    let (payload, _) = payload::budget_tick(&cost, Some(priced), Some(priced));
    store
        .append(RecordDraft::new(
            EventType::BudgetTick,
            run_id,
            "2026-12-18T00:00:01Z",
            Source::hutch("test"),
            payload,
        ))
        .expect("append tick");
}

pub fn append_unmapped(store: &Store, run_id: &str, index: usize) {
    store
        .append_unmapped(
            run_id,
            "acp",
            "stream delta",
            Json::object(vec![("index", Json::from(index as u64))]),
        )
        .expect("append unmapped");
}

pub fn append_from_second_handle(path: &Path) {
    let other = Store::open(path).expect("second handle");
    let input = CostInput {
        cost_id: "cost-2".to_string(),
        generation_id: None,
        serving_endpoint: Some("endpoint".to_string()),
        model: "model".to_string(),
        provider: "provider".to_string(),
        input_tokens: 1,
        output_tokens: 1,
        cached_input_tokens: 0,
        cache_write_input_tokens: 0,
        cache_write_rate_per_token: None,
        total_tokens: 2,
        unit_prices: Some(UnitPrices {
            prompt: 0.000002,
            completion: 0.000002,
            cache_read: 0.0,
        }),
        provider_cost_usd: None,
        reconciliation: Reconciliation::Unavailable,
    };
    let (cost, _) = payload::budget_tick(&input, Some(0.000004), Some(0.000004));
    other
        .append(RecordDraft::new(
            EventType::BudgetTick,
            "run-1",
            "2026-12-18T00:00:02Z",
            Source::hutch("test"),
            cost,
        ))
        .expect("second handle tick");
}

pub type Snapshots = (Vec<String>, String, hutch_daemon::store::Total);

pub fn snapshots(store: &Store) -> Snapshots {
    let runs = store
        .runs()
        .expect("runs")
        .iter()
        .map(|run| run.to_json().to_string())
        .collect();
    let detail = store
        .run("run-1")
        .expect("run")
        .expect("detail")
        .to_json()
        .to_string();
    let spend = store.spend().expect("spend").run_total("run-1");
    (runs, detail, spend)
}

pub fn percentiles(mut values: Vec<f64>) -> (f64, f64) {
    values.sort_by(|left, right| left.partial_cmp(right).expect("finite"));
    let median = values[values.len() / 2];
    let rank = ((values.len() as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(values.len() - 1);
    (median, values[rank])
}

pub fn measure_appends(store: &Store, run_id: &str, count: usize, offset: usize) -> Vec<f64> {
    let mut samples = Vec::with_capacity(count);
    for index in offset..offset + count {
        let started = Instant::now();
        append_unmapped(store, run_id, index);
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    samples
}

pub fn count_records(path: &Path) -> usize {
    std::fs::read_to_string(path)
        .expect("read fixture")
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count()
}
