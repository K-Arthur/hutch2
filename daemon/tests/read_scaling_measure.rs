//! Manual append-latency measurement against PERF-BASELINE fixtures.
//! Set `HUTCH_PERF_FIXTURE_DIR` to a fixture base containing
//! `transcript/events.jsonl` and run with `--ignored --nocapture`.

#[path = "read_scaling_support/mod.rs"]
mod support;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use hutch_daemon::store::Store;

use support::*;

#[test]
#[ignore = "manual fixture measurement: set HUTCH_PERF_FIXTURE_DIR to a transcript dir"]
fn measure_append_latency_with_concurrent_reads() {
    let fixture =
        PathBuf::from(std::env::var("HUTCH_PERF_FIXTURE_DIR").expect("HUTCH_PERF_FIXTURE_DIR"));
    let source = fixture.join("transcript").join("events.jsonl");
    let dir = TempDir::new("measure");
    let target = dir.transcript();
    std::fs::create_dir_all(target.parent().expect("parent")).expect("dir");
    std::fs::copy(&source, &target).expect("copy fixture");
    let store = Arc::new(Store::open(&target).expect("open fixture"));
    start(&store, "perf-append-run", Some("session-perf"));
    let quiet = measure_appends(&store, "perf-append-run", 80, 0);
    let (loaded, reads) = loaded_appends(&store);
    let (quiet_median, quiet_p95) = percentiles(quiet);
    let (loaded_median, loaded_p95) = percentiles(loaded);
    println!(
        "APPEND_RESULT {{\"records\":{},\"quiet_median_ms\":{quiet_median:.3},\"quiet_p95_ms\":{quiet_p95:.3},\"loaded_median_ms\":{loaded_median:.3},\"loaded_p95_ms\":{loaded_p95:.3},\"read_loops\":{reads}}}",
        count_records(&source)
    );
}

fn loaded_appends(store: &Arc<Store>) -> (Vec<f64>, u64) {
    let stop = Arc::new(AtomicBool::new(false));
    let reads = Arc::new(AtomicU64::new(0));
    let mut readers = Vec::new();
    for kind in 0..4 {
        let store = Arc::clone(store);
        let stop = Arc::clone(&stop);
        let reads = Arc::clone(&reads);
        readers.push(std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                read_once(&store, kind);
                reads.fetch_add(1, Ordering::Relaxed);
            }
        }));
    }
    std::thread::sleep(Duration::from_millis(50));
    let loaded = measure_appends(store, "perf-append-run", 120, 80);
    stop.store(true, Ordering::SeqCst);
    for reader in readers {
        reader.join().expect("reader join");
    }
    (loaded, reads.load(Ordering::Relaxed))
}

fn read_once(store: &Store, kind: usize) {
    match kind {
        0 => {
            let _ = store.runs_page(None, 50).expect("runs page");
        }
        1 => {
            let _ = store.run("run-00000").expect("run detail");
        }
        2 => {
            let _ = store.spend().expect("spend");
        }
        _ => {
            let _ = store.records().expect("records");
        }
    }
}
