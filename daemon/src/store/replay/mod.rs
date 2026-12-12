//! Replays the parsed S0.4 transcript through the real store. The fixture is
//! the spike's 35 ordered records; the translation lives in `map`, `tools` and
//! `helpers`.

mod context;
mod helpers;
mod map;
mod tools;

use std::collections::HashMap;
use std::path::Path;

use crate::json::{self, Json};
use crate::store::cost::{self, Total};

use super::{Rollup, RunView, Store, StoreError};
use context::{Context, Expected, read_context};

pub struct ReplayReport {
    pub input_records: usize,
    pub stored_records: usize,
    pub events: usize,
    pub unmapped: usize,
    pub flagged_unmapped: usize,
    pub computed_usd: Option<f64>,
    pub expected_computed_usd: f64,
    pub model_level_usd: f64,
    pub provider_usd: f64,
    pub run_ends: usize,
    pub tool_calls_joined: usize,
    pub approvals_joined: usize,
    pub receipts_joined: usize,
    pub counts_match: bool,
    pub rollup_matches: bool,
    pub run_totals_match: bool,
    pub joins_match: bool,
    pub run_totals: Vec<(String, Option<f64>)>,
    pub rollup_runs: Vec<(String, Option<f64>)>,
    pub rollup_days: Vec<(String, Option<f64>)>,
    pub rollup_bots: Vec<(String, Option<f64>)>,
}

impl ReplayReport {
    pub fn passed(&self) -> bool {
        self.counts_match && self.rollup_matches && self.run_totals_match && self.joins_match
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("input_records", Json::from(self.input_records)),
            ("stored_records", Json::from(self.stored_records)),
            ("events", Json::from(self.events)),
            ("unmapped", Json::from(self.unmapped)),
            ("flagged_unmapped", Json::from(self.flagged_unmapped)),
            ("computed_usd", Json::from(self.computed_usd)),
            (
                "expected_computed_usd",
                Json::from(self.expected_computed_usd),
            ),
            ("model_level_usd", Json::from(self.model_level_usd)),
            ("provider_usd", Json::from(self.provider_usd)),
            ("run_ends", Json::from(self.run_ends)),
            ("tool_calls_joined", Json::from(self.tool_calls_joined)),
            ("approvals_joined", Json::from(self.approvals_joined)),
            ("receipts_joined", Json::from(self.receipts_joined)),
            ("counts_match", Json::from(self.counts_match)),
            ("rollup_matches", Json::from(self.rollup_matches)),
            ("run_totals_match", Json::from(self.run_totals_match)),
            ("joins_match", Json::from(self.joins_match)),
            ("passed", Json::from(self.passed())),
            (
                "run_totals",
                Json::Array(
                    self.run_totals
                        .iter()
                        .map(|(run_id, total)| {
                            Json::object(vec![
                                ("run_id", Json::string(run_id)),
                                ("computed_usd", Json::from(*total)),
                            ])
                        })
                        .collect(),
                ),
            ),
            ("rollup_runs", Json::Array(rollup_json(&self.rollup_runs))),
            ("rollup_days", Json::Array(rollup_json(&self.rollup_days))),
            ("rollup_bots", Json::Array(rollup_json(&self.rollup_bots))),
        ])
    }
}

fn rollup_json(values: &[(String, Option<f64>)]) -> Vec<Json> {
    values
        .iter()
        .map(|(scope_id, total)| {
            Json::object(vec![
                ("scope_id", Json::string(scope_id)),
                ("spent_usd", Json::from(*total)),
            ])
        })
        .collect()
}

pub(crate) struct ReplayState {
    pub context: Context,
    pub active_run: Option<String>,
    pub run_totals: HashMap<String, Total>,
    pub session_total: Total,
    pub approvals: Vec<Approval>,
    pub proposal_approval: HashMap<String, Option<String>>,
    pub proposal_input: HashMap<String, Json>,
    pub proposal_at: HashMap<String, String>,
    pub run_ends: usize,
}

pub(crate) struct Approval {
    pub approval_id: String,
    pub tool: String,
    pub consumed: bool,
}

impl ReplayState {
    fn new(context: Context) -> Self {
        Self {
            context,
            active_run: None,
            run_totals: HashMap::new(),
            session_total: Total::new(),
            approvals: Vec::new(),
            proposal_approval: HashMap::new(),
            proposal_input: HashMap::new(),
            proposal_at: HashMap::new(),
            run_ends: 0,
        }
    }

    pub fn run_total(&self, run_id: &str) -> Total {
        self.run_totals
            .get(run_id)
            .copied()
            .unwrap_or_else(Total::new)
    }

    pub fn current_money(&self, run_id: &str) -> super::Money {
        let total = self.run_total(run_id);
        match total.spent_usd() {
            Some(value) => super::Money::hutch(value),
            None => super::Money::unknown(),
        }
    }

    pub fn next_approval(&mut self, tool: &str) -> Option<String> {
        let approval = self
            .approvals
            .iter_mut()
            .rev()
            .find(|approval| !approval.consumed && approval.tool == tool)?;
        approval.consumed = true;
        Some(approval.approval_id.clone())
    }

    pub fn approval_for(&self, tool: &str) -> Option<String> {
        self.approvals
            .iter()
            .rev()
            .find(|approval| approval.tool == tool)
            .map(|approval| approval.approval_id.clone())
    }

    fn apply_unmapped(&mut self, store: &Store, record: &Json) -> Result<(), StoreError> {
        let run_id = self
            .active_run
            .clone()
            .unwrap_or_else(|| format!("session:{}", self.context.session_id));
        let source = helpers::source_label(record)?;
        let reason = helpers::string(record, "reason")?;
        store.append_unmapped(&run_id, &source, reason, record.clone())?;
        Ok(())
    }
}

pub fn replay_s0_4(store: &Store, fixture_dir: &Path) -> Result<ReplayReport, StoreError> {
    let context = read_context(fixture_dir)?;
    let path = fixture_dir.join("transcript.c3.jsonl");
    let text = std::fs::read_to_string(&path).map_err(|source| StoreError::Io {
        context: format!("read {}", path.display()),
        source,
    })?;
    let mut state = ReplayState::new(context);
    let mut input_records = 0;
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let wrapper = json::parse(line).map_err(|error| StoreError::Json {
            context: "parse S0.4 fixture line".to_string(),
            source: error,
        })?;
        input_records += 1;
        let record = wrapper
            .get("record")
            .ok_or_else(|| StoreError::Invalid("S0.4 fixture line has no record".to_string()))?;
        match wrapper.get("record_kind").and_then(Json::as_str) {
            Some("unmapped") => state.apply_unmapped(store, record)?,
            Some("event") => {
                map::apply(&mut state, store, record)?;
            }
            _ => {
                return Err(StoreError::Invalid(
                    "S0.4 fixture line has no record_kind".to_string(),
                ));
            }
        }
    }
    finish(store, state, input_records)
}

struct Counts {
    events: usize,
    unmapped: usize,
    flagged: usize,
}

fn counts(records: &[Json]) -> Counts {
    Counts {
        events: records
            .iter()
            .filter(|record| record.get("type").is_some())
            .count(),
        unmapped: records
            .iter()
            .filter(|record| record.get("record_kind").and_then(Json::as_str) == Some("unmapped"))
            .count(),
        flagged: records
            .iter()
            .filter(|record| record.get("mapped").and_then(Json::as_bool) == Some(false))
            .count(),
    }
}

fn join_counts(store: &Store, runs: &[RunView]) -> Result<(usize, usize, usize), StoreError> {
    let mut tool_calls = 0;
    let mut approvals = 0;
    let mut receipts = 0;
    for run in runs {
        let Some(detail) = store.run(&run.run_id)? else {
            continue;
        };
        tool_calls += detail.tool_calls.len();
        approvals += detail
            .tool_calls
            .iter()
            .filter(|call| call.approval.is_some())
            .count();
        receipts += detail
            .tool_calls
            .iter()
            .filter(|call| call.receipt.is_some())
            .count();
    }
    Ok((tool_calls, approvals, receipts))
}

fn scope_totals(rollups: &[Rollup]) -> Vec<(String, Option<f64>)> {
    rollups
        .iter()
        .map(|rollup| (rollup.scope_id.clone(), rollup.total.spent_usd()))
        .collect()
}

fn totals_match(actual: &[(String, Option<f64>)], expected: &HashMap<String, f64>) -> bool {
    expected.iter().all(|(run_id, expected_total)| {
        actual
            .iter()
            .find(|(actual_id, _)| actual_id == run_id)
            .and_then(|(_, total)| *total)
            .is_some_and(|total| close(total, *expected_total))
    })
}

fn comparisons(
    input_records: usize,
    records: usize,
    counts: &Counts,
    computed: Option<f64>,
    run_totals: &[(String, Option<f64>)],
    joins: (usize, usize, usize, usize),
    expected: &Expected,
) -> (bool, bool, bool, bool) {
    let counts_match = input_records == expected.raw_records
        && input_records == records
        && counts.events == expected.events
        && counts.unmapped == expected.unmapped
        && counts.flagged == counts.unmapped;
    let rollup_matches = computed.is_some_and(|value| close(value, expected.computed_usd));
    let run_totals_match = totals_match(run_totals, &expected.run_totals);
    let joins_match = joins.0 == expected.run_ends
        && joins.1 == expected.tool_calls
        && joins.2 == expected.approvals
        && joins.3 == expected.receipts;
    (counts_match, rollup_matches, run_totals_match, joins_match)
}

fn finish(
    store: &Store,
    state: ReplayState,
    input_records: usize,
) -> Result<ReplayReport, StoreError> {
    let records = store.records()?;
    let counts = counts(&records);
    let run_views = store.runs()?;
    let (tool_calls, approvals, receipts) = join_counts(store, &run_views)?;
    let joins = (state.run_ends, tool_calls, approvals, receipts);
    let rollups = store.rollups()?;
    let mut run_totals: Vec<(String, Option<f64>)> = state
        .run_totals
        .iter()
        .map(|(run_id, total)| (run_id.clone(), total.spent_usd()))
        .collect();
    run_totals.sort_by(|left, right| left.0.cmp(&right.0));
    let computed_usd = state.session_total.spent_usd();
    let (counts_match, rollup_matches, run_totals_match, joins_match) = comparisons(
        input_records,
        records.len(),
        &counts,
        computed_usd,
        &run_totals,
        joins,
        &state.context.expected,
    );
    Ok(ReplayReport {
        input_records,
        stored_records: records.len(),
        events: counts.events,
        unmapped: counts.unmapped,
        flagged_unmapped: counts.flagged,
        computed_usd,
        expected_computed_usd: state.context.expected.computed_usd,
        model_level_usd: state.context.expected.model_level_usd,
        provider_usd: state.context.expected.provider_usd,
        run_ends: state.run_ends,
        tool_calls_joined: tool_calls,
        approvals_joined: approvals,
        receipts_joined: receipts,
        counts_match,
        rollup_matches,
        run_totals_match,
        joins_match,
        run_totals,
        rollup_runs: scope_totals(&rollups.runs),
        rollup_days: scope_totals(&rollups.days),
        rollup_bots: scope_totals(&rollups.bots),
    })
}

fn close(actual: f64, expected: f64) -> bool {
    (cost::rounded_usd(actual) - cost::rounded_usd(expected)).abs() < 0.000000005
}
