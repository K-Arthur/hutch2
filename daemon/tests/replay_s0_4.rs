#[path = "support/mod.rs"]
mod support;

use std::path::PathBuf;

use hutch_daemon::json::{self, Json};
use hutch_daemon::store::{ReplayReport, Store, replay_s0_4, rounded_usd};
use hutch_daemon::supervisor::paths;

use support::TestDir;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/s0.4")
}

fn replay(dir: &TestDir) -> (Store, ReplayReport) {
    let store =
        Store::open(paths::transcript_path(&dir.app_data())).expect("open transcript store");
    let report = replay_s0_4(&store, &fixture()).expect("replay S0.4");
    (store, report)
}

fn assert_unmapped_preserved(store: &Store) {
    let text = std::fs::read_to_string(fixture().join("transcript.c3.jsonl")).expect("fixture");
    let stored = store.records().expect("records");
    let stored_unmapped: Vec<&Json> = stored
        .iter()
        .filter(|record| record.get("record_kind").and_then(Json::as_str) == Some("unmapped"))
        .collect();
    let mut checked = 0;
    for line in text.lines() {
        let wrapper: Json = json::parse(line).expect("parse fixture line");
        if wrapper.get("record_kind").and_then(Json::as_str) != Some("unmapped") {
            continue;
        }
        let original = wrapper.get("record").expect("record");
        assert!(
            stored_unmapped
                .iter()
                .any(|record| record.get("raw") == Some(original)),
            "unmapped raw entry was not preserved"
        );
        checked += 1;
    }
    assert_eq!(checked, 19);
}

#[test]
fn s0_4_replays_losslessly_and_prices_the_endpoint() {
    let dir = TestDir::new("replay-lossless");
    let (store, report) = replay(&dir);
    assert_eq!(report.input_records, 35);
    assert_eq!(report.stored_records, 35);
    assert_eq!(report.events, 16);
    assert_eq!(report.unmapped, 19);
    assert_eq!(report.flagged_unmapped, 19);
    assert!(report.counts_match);
    assert!(report.rollup_matches);
    assert!(report.run_totals_match);
    assert!(report.joins_match);
    assert!(report.passed());
    let computed = report.computed_usd.expect("priced");
    assert_eq!(rounded_usd(computed), 0.00015904, "endpoint rollup");
    assert_ne!(
        rounded_usd(computed),
        0.00023511,
        "the model-level figure is not the target"
    );
    assert_unmapped_preserved(&store);
}

#[test]
fn s0_4_read_apis_return_the_replayed_runs() {
    let dir = TestDir::new("replay-reads");
    let (store, report) = replay(&dir);
    let runs = store.runs().expect("runs");
    assert_eq!(runs.len(), 2);
    let first = runs
        .iter()
        .find(|run| run.run_id.ends_with("-t1"))
        .expect("first run");
    assert_eq!(first.state, "completed");
    assert!(first.terminal);
    assert_eq!(
        rounded_usd(first.cost.spent_usd().expect("priced")),
        0.00012408
    );
    let detail = store.run(&first.run_id).expect("detail").expect("run");
    assert_eq!(detail.tool_calls.len(), 1);
    assert_eq!(detail.events.len(), 8);
    assert_eq!(detail.unmapped.len(), 10);
    let call = detail.tool_calls.first().expect("tool call");
    assert!(call.approval.is_some() && call.receipt.is_some());
    assert_ne!(
        call.approval.as_ref().expect("approval").approval_id,
        call.tool_call_id
    );
    let second = runs
        .iter()
        .find(|run| run.run_id.ends_with("-t2"))
        .expect("second run");
    let second_detail = store.run(&second.run_id).expect("detail").expect("run");
    assert_eq!(second_detail.tool_calls.len(), 1);
    assert_eq!(second_detail.events.len(), 8);
    assert_eq!(second_detail.unmapped.len(), 3);
    let rollups = store.rollups().expect("rollups");
    let day = rollups
        .days
        .iter()
        .find(|day| day.scope_id == "2026-12-11")
        .expect("day");
    assert_eq!(day.total.spent_usd(), report.computed_usd);
    let bot = rollups
        .bots
        .iter()
        .find(|bot| bot.scope_id == "default")
        .expect("bot");
    assert_eq!(bot.total.spent_usd(), report.computed_usd);
}
