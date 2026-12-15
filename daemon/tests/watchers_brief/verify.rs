use std::collections::BTreeSet;
use std::path::Path;

use hutch_daemon::json::Json;
use hutch_daemon::scheduler::parse_utc;
use hutch_daemon::sha256::sha256_file;

use crate::harness::Harness;
use crate::helpers::{calendar_block_hash, get_json, text};

pub fn verify_line(harness: &Harness, line: &Json, records: &[Json]) {
    assert!(
        text(line, "line_id").is_some(),
        "line has no line_id: {line}"
    );
    assert!(text(line, "text").is_some(), "line has no text: {line}");
    let source = line.get("source").expect("line source");
    let kind = source
        .get("kind")
        .and_then(Json::as_str)
        .expect("source kind");
    let id = source.get("id").and_then(Json::as_str).expect("source id");
    assert!(!id.is_empty(), "source id is empty");
    match kind {
        "mail" | "folder" | "calendar" => verify_watch_source(source, kind, id, records),
        "run" => verify_run_source(harness, source, id, records),
        "approval" => verify_approval_source(harness, source, id, records),
        "standing_rule" => {}
        other => panic!("unexpected source kind {other}"),
    }
}

fn verify_watch_source(source: &Json, kind: &str, id: &str, records: &[Json]) {
    let seq = source
        .get("store_seq")
        .and_then(Json::as_u64)
        .expect("watch source store_seq");
    let record = record_at(records, seq);
    assert_eq!(
        record.get("source").and_then(Json::as_str),
        Some("hutch:watcher")
    );
    assert_eq!(
        record.get("reason").and_then(Json::as_str),
        Some("watch diff")
    );
    let raw = record.get("raw").expect("watch diff raw");
    assert_eq!(
        raw.get("source_id").and_then(Json::as_str),
        source.get("watcher_id").and_then(Json::as_str)
    );
    assert_eq!(raw.get("watcher_kind").and_then(Json::as_str), Some(kind));
    let change = raw
        .get("changes")
        .and_then(Json::as_array)
        .and_then(|items| {
            items.iter().find(|item| {
                item.get("item_id").and_then(Json::as_str) == Some(id)
                    && item.get("change").and_then(Json::as_str)
                        == source.get("change").and_then(Json::as_str)
            })
        })
        .expect("change appears in the watch diff record");
    assert_eq!(
        change.get("fingerprint_after"),
        source.get("fingerprint_after")
    );
    assert_eq!(change.get("path"), source.get("path"));
    if source.get("change").and_then(Json::as_str) != Some("removed") {
        verify_watch_path(source, kind, id);
    }
}

fn verify_watch_path(source: &Json, kind: &str, id: &str) {
    let path = source.get("path").and_then(Json::as_str).expect("path");
    let expected = source
        .get("fingerprint_after")
        .and_then(Json::as_str)
        .expect("fingerprint_after");
    if kind == "calendar" {
        let text = std::fs::read_to_string(path).expect("calendar file");
        assert_eq!(
            calendar_block_hash(&text, id).as_deref(),
            Some(expected),
            "calendar item {id} hash"
        );
    } else {
        assert_eq!(
            sha256_file(Path::new(path)).expect("hash watched file"),
            expected
        );
    }
}

fn verify_run_source(harness: &Harness, source: &Json, id: &str, records: &[Json]) {
    let seq = source
        .get("store_seq")
        .and_then(Json::as_u64)
        .expect("run source store_seq");
    let record = record_at(records, seq);
    assert_eq!(
        record.get("source").and_then(Json::as_str),
        Some("hutch:digest")
    );
    assert_eq!(
        record.get("reason").and_then(Json::as_str),
        Some("morning digest")
    );
    let raw = record.get("raw").expect("digest raw");
    assert_eq!(
        raw.get("digest_id").and_then(Json::as_str),
        source.get("digest_id").and_then(Json::as_str)
    );
    let found = raw
        .get("runs")
        .and_then(Json::as_array)
        .and_then(|runs| {
            runs.iter()
                .find(|run| run.get("run_id").and_then(Json::as_str) == Some(id))
        })
        .expect("run appears in the digest record");
    assert!(found.get("run_id").is_some());
    let store = harness.open_store();
    assert!(
        store.run(id).expect("run detail").is_some(),
        "run {id} opens from the store"
    );
    let expected = format!("#/runs/{id}");
    assert_eq!(
        source.get("href").and_then(Json::as_str),
        Some(expected.as_str())
    );
    for seq in source
        .get("run_records")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(Json::as_u64)
    {
        let _ = record_at(records, seq);
    }
}

fn verify_approval_source(harness: &Harness, source: &Json, id: &str, records: &[Json]) {
    let seq = source
        .get("store_seq")
        .and_then(Json::as_u64)
        .expect("approval source store_seq");
    let record = record_at(records, seq);
    assert_eq!(
        record.get("type").and_then(Json::as_str),
        Some("approval.requested")
    );
    assert_eq!(
        record
            .get("payload")
            .and_then(|payload| payload.get("approval_id"))
            .and_then(Json::as_str),
        Some(id)
    );
    assert_eq!(
        record.get("run_id").and_then(Json::as_str),
        source.get("run_id").and_then(Json::as_str)
    );
    let expected = format!("#/approvals?approval={id}");
    assert_eq!(
        source.get("href").and_then(Json::as_str),
        Some(expected.as_str())
    );
    let (status, approvals) = get_json(harness, "/v1/approvals");
    assert_eq!(status, 200);
    let approval = approvals
        .as_array()
        .expect("approvals array")
        .iter()
        .find(|item| item.get("id").and_then(Json::as_str) == Some(id))
        .expect("approval is in the real queue");
    assert_eq!(
        approval.get("run_id").and_then(Json::as_str),
        source.get("run_id").and_then(Json::as_str)
    );
}

fn record_at(records: &[Json], seq: u64) -> &Json {
    records
        .iter()
        .find(|record| record.get("store_seq").and_then(Json::as_u64) == Some(seq))
        .unwrap_or_else(|| panic!("no store record at seq {seq}"))
}

struct AuditTally {
    created: u64,
    used: u64,
    revoked: u64,
    records: BTreeSet<u64>,
    rules: BTreeSet<String>,
}

pub fn verify_audit_line(line: &Json, records: &[Json]) {
    let source = line.get("source").expect("audit source");
    assert_eq!(
        source.get("kind").and_then(Json::as_str),
        Some("standing_rule")
    );
    let start = source
        .get("window_start")
        .and_then(Json::as_str)
        .expect("window start");
    let end = source
        .get("window_end")
        .and_then(Json::as_str)
        .expect("window end");
    let tally = audit_tally(
        records,
        parse_utc(start).expect("start"),
        parse_utc(end).expect("end"),
    );
    let counts = line.get("counts").expect("audit counts");
    assert_eq!(
        counts.get("created").and_then(Json::as_u64),
        Some(tally.created)
    );
    assert_eq!(counts.get("used").and_then(Json::as_u64), Some(tally.used));
    assert_eq!(
        counts.get("revoked").and_then(Json::as_u64),
        Some(tally.revoked)
    );
    assert_eq!(counts.get("expired").and_then(Json::as_u64), Some(0));
    for seq in source
        .get("records")
        .and_then(Json::as_array)
        .expect("audit records")
        .iter()
        .filter_map(Json::as_u64)
    {
        let record = record_at(records, seq);
        assert_eq!(
            record.get("type").and_then(Json::as_str),
            Some("standing_rule")
        );
    }
    verify_audit_refs(source, &tally);
}

fn audit_tally(records: &[Json], start_epoch: i64, end_epoch: i64) -> AuditTally {
    let mut tally = AuditTally {
        created: 0,
        used: 0,
        revoked: 0,
        records: BTreeSet::new(),
        rules: BTreeSet::new(),
    };
    for record in records {
        if record.get("type").and_then(Json::as_str) != Some("standing_rule") {
            continue;
        }
        let stamp = record
            .get("occurred_at")
            .and_then(Json::as_str)
            .expect("occurred_at");
        let epoch = parse_utc(stamp).expect("epoch");
        if epoch <= start_epoch || epoch > end_epoch {
            continue;
        }
        let payload = record.get("payload").expect("payload");
        let event = payload.get("event").and_then(Json::as_str).unwrap_or("");
        match event {
            "created" => tally.created += 1,
            "used" => {
                tally.used += payload
                    .get("uses_delta")
                    .and_then(Json::as_u64)
                    .unwrap_or(0)
            }
            "revoked" => tally.revoked += 1,
            _ => continue,
        }
        if let Some(seq) = record.get("store_seq").and_then(Json::as_u64) {
            tally.records.insert(seq);
        }
        if let Some(rule_id) = payload.get("rule_id").and_then(Json::as_str) {
            tally.rules.insert(rule_id.to_string());
        }
    }
    tally
}

fn verify_audit_refs(source: &Json, tally: &AuditTally) {
    let listed = source
        .get("records")
        .and_then(Json::as_array)
        .expect("audit records");
    for seq in &tally.records {
        assert!(
            listed.iter().any(|value| value.as_u64() == Some(*seq)),
            "audit line omits record {seq}"
        );
    }
    let rule_ids = source
        .get("rule_ids")
        .and_then(Json::as_array)
        .expect("rule ids");
    for rule_id in &tally.rules {
        assert!(
            rule_ids
                .iter()
                .any(|value| value.as_str() == Some(rule_id.as_str())),
            "audit line omits rule {rule_id}"
        );
    }
}
