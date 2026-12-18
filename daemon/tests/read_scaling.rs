//! Read-model scaling and append-concurrency tests.
//!
//! Edge cases covered: reads after a second store handle appends (tail sync),
//! reopen equivalence between the live maintained index and the open-time
//! fold, and concurrent heavy reads with live appends.

#[path = "read_scaling_support/mod.rs"]
mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use hutch_daemon::json::Json;
use hutch_daemon::store::Store;

use support::*;

#[test]
fn second_handle_appends_reach_maintained_reads_and_reopen_agrees() {
    let dir = TempDir::new("second-handle");
    let path = dir.transcript();
    let store = Arc::new(Store::open(&path).expect("open"));
    start(&store, "run-1", Some("session-1"));
    tick(&store, "run-1", "cost-1", 0.000001);
    store
        .append_unmapped(
            "run-1",
            "hutch:channel",
            "channel message",
            Json::object(vec![("job_chat_id", Json::string("job-1"))]),
        )
        .expect("channel message");
    append_from_second_handle(&path);

    let detail = store.run("run-1").expect("detail").expect("run");
    assert_eq!(detail.events.len(), 3);
    assert_eq!(store.spend().expect("spend").run_total("run-1").ticks, 2);
    assert_eq!(store.runs().expect("runs")[0].cost.ticks, 2);
    assert_eq!(store.records().expect("records").len(), 4);
    let live = snapshots(&store);
    drop(store);

    let reopened = Store::open(&path).expect("reopen");
    assert_eq!(snapshots(&reopened), live);
}

#[test]
fn appends_complete_while_heavy_reads_run_concurrently() {
    let dir = TempDir::new("concurrent");
    let store = Arc::new(Store::open(dir.transcript()).expect("open"));
    start(&store, "run-1", Some("session-1"));
    tick(&store, "run-1", "cost-1", 0.000001);
    let stop = Arc::new(AtomicBool::new(false));
    let reads = Arc::new(AtomicU64::new(0));
    let mut readers = Vec::new();
    for kind in 0..4 {
        let store = Arc::clone(&store);
        let stop = Arc::clone(&stop);
        let reads = Arc::clone(&reads);
        readers.push(std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                read_once(&store, kind);
                reads.fetch_add(1, Ordering::Relaxed);
            }
        }));
    }
    for index in 0..40 {
        append_unmapped(&store, "run-1", index);
    }
    stop.store(true, Ordering::SeqCst);
    for reader in readers {
        reader.join().expect("reader join");
    }
    assert!(reads.load(Ordering::Relaxed) > 0);
    let records = store.records().expect("records");
    assert_eq!(records.len(), 2 + 40);
    let detail = store.run("run-1").expect("detail").expect("run");
    assert_eq!(detail.events.len(), 2);
    assert_eq!(detail.unmapped.len(), 40);
}

pub fn read_once(store: &Store, kind: usize) {
    match kind {
        0 => {
            let _ = store.runs_page(None, 50).expect("runs page");
        }
        1 => {
            let _ = store.run("run-1").expect("run detail");
        }
        2 => {
            let _ = store.spend().expect("spend");
        }
        _ => {
            let _ = store.records().expect("records");
        }
    }
}
