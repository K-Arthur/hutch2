use std::collections::BTreeSet;

use hutch_policy::RuleState;

use crate::json::Json;
use crate::scheduler::parse_utc;

pub struct RuleAudit {
    pub created: u64,
    pub used: u64,
    pub expired: u64,
    pub revoked: u64,
    pub rule_ids: Vec<String>,
    pub records: Vec<u64>,
}

#[derive(Default)]
struct Accumulator {
    created: u64,
    used: u64,
    expired: u64,
    revoked: u64,
    rule_ids: BTreeSet<String>,
    records: BTreeSet<u64>,
}

pub fn audit_standing_rules(
    records: &[Json],
    window_start: &str,
    window_end: &str,
) -> Result<RuleAudit, String> {
    let start_epoch = parse_utc(window_start)?;
    let end_epoch = parse_utc(window_end)?;
    if end_epoch < start_epoch {
        return Err("standing-rule audit window ends before it starts".to_string());
    }
    let mut accumulator = Accumulator::default();
    let mut replay_records = Vec::new();
    for record in records {
        if record.get("type").and_then(Json::as_str) != Some("standing_rule") {
            continue;
        }
        let occurred_at = record
            .get("occurred_at")
            .and_then(Json::as_str)
            .ok_or_else(|| "standing_rule record has no occurred_at".to_string())?;
        let epoch = parse_utc(occurred_at)?;
        if epoch <= end_epoch {
            replay_records.push(record.clone());
        }
        if epoch <= start_epoch || epoch > end_epoch {
            continue;
        }
        count_event(record, &mut accumulator)?;
    }
    count_expired(
        &replay_records,
        &replay_records,
        window_end,
        start_epoch,
        end_epoch,
        &mut accumulator,
    )?;
    Ok(RuleAudit {
        created: accumulator.created,
        used: accumulator.used,
        expired: accumulator.expired,
        revoked: accumulator.revoked,
        rule_ids: accumulator.rule_ids.into_iter().collect(),
        records: accumulator.records.into_iter().collect(),
    })
}

fn count_event(record: &Json, accumulator: &mut Accumulator) -> Result<(), String> {
    let payload = record
        .get("payload")
        .ok_or_else(|| "standing_rule record has no payload".to_string())?;
    let event = payload
        .get("event")
        .and_then(Json::as_str)
        .ok_or_else(|| "standing_rule record has no event".to_string())?;
    let seq = record.get("store_seq").and_then(Json::as_u64);
    match event {
        "created" => {
            accumulator.created += 1;
            record_rule(payload, seq, accumulator)?;
        }
        "used" => {
            let delta = payload
                .get("uses_delta")
                .and_then(Json::as_u64)
                .ok_or_else(|| "standing_rule.used has no uses_delta".to_string())?;
            accumulator.used += delta;
            record_rule(payload, seq, accumulator)?;
        }
        "revoked" => {
            accumulator.revoked += 1;
            record_rule(payload, seq, accumulator)?;
        }
        _ => {}
    }
    Ok(())
}

fn record_rule(
    payload: &Json,
    seq: Option<u64>,
    accumulator: &mut Accumulator,
) -> Result<(), String> {
    let rule_id = payload
        .get("rule_id")
        .and_then(Json::as_str)
        .ok_or_else(|| "standing_rule event has no rule_id".to_string())?;
    accumulator.rule_ids.insert(rule_id.to_string());
    if let Some(seq) = seq {
        accumulator.records.insert(seq);
    }
    Ok(())
}

fn count_expired(
    records: &[Json],
    replay_records: &[Json],
    window_end: &str,
    start_epoch: i64,
    end_epoch: i64,
    accumulator: &mut Accumulator,
) -> Result<(), String> {
    let snapshot = super::rules::snapshot_rules(replay_records)?;
    for (rule_id, rule) in &snapshot {
        if rule.effective_state(window_end) != RuleState::Expired {
            continue;
        }
        let expires_epoch = parse_utc(&rule.expires_at)?;
        if expires_epoch <= start_epoch || expires_epoch > end_epoch {
            continue;
        }
        accumulator.expired += 1;
        accumulator.rule_ids.insert(rule_id.clone());
        for record in records {
            if !rule_definition(record, rule_id) {
                continue;
            }
            if let Some(seq) = record.get("store_seq").and_then(Json::as_u64) {
                accumulator.records.insert(seq);
            }
        }
    }
    Ok(())
}

fn rule_definition(record: &Json, rule_id: &str) -> bool {
    let Some(payload) = record.get("payload") else {
        return false;
    };
    if payload.get("rule_id").and_then(Json::as_str) != Some(rule_id) {
        return false;
    }
    matches!(
        payload.get("event").and_then(Json::as_str),
        Some("created" | "edited")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(seq: u64, occurred_at: &str, payload: Json) -> Json {
        Json::object(vec![
            ("store_seq", Json::from(seq)),
            ("type", Json::string("standing_rule")),
            ("occurred_at", Json::string(occurred_at)),
            ("payload", payload),
        ])
    }

    fn created(seq: u64, rule_id: &str, occurred_at: &str, expires_at: &str) -> Json {
        record(
            seq,
            occurred_at,
            Json::object(vec![
                ("event", Json::string("created")),
                ("rule_id", Json::string(rule_id)),
                ("action_class", Json::string("write")),
                (
                    "scope",
                    Json::object(vec![
                        ("kind", Json::string("action_class")),
                        ("value", Json::string("write")),
                    ]),
                ),
                ("expires_at", Json::string(expires_at)),
                ("max_uses", Json::from(10u32)),
                ("uses_delta", Json::from(0u32)),
            ]),
        )
    }

    fn used(seq: u64, rule_id: &str, occurred_at: &str) -> Json {
        record(
            seq,
            occurred_at,
            Json::object(vec![
                ("event", Json::string("used")),
                ("rule_id", Json::string(rule_id)),
                ("uses_delta", Json::from(1u32)),
                ("decision_id", Json::string("decision-1")),
            ]),
        )
    }

    fn revoked(seq: u64, rule_id: &str, occurred_at: &str) -> Json {
        record(
            seq,
            occurred_at,
            Json::object(vec![
                ("event", Json::string("revoked")),
                ("rule_id", Json::string(rule_id)),
                ("uses_delta", Json::from(0u32)),
            ]),
        )
    }

    #[test]
    fn audit_counts_created_used_expired_and_revoked_in_window() {
        let records = vec![
            created(
                1,
                "rule-old",
                "2026-12-14T23:00:00Z",
                "2026-12-16T00:00:00Z",
            ),
            created(
                2,
                "rule-expire",
                "2026-12-15T01:00:00Z",
                "2026-12-15T05:00:00Z",
            ),
            created(
                3,
                "rule-revoke",
                "2026-12-15T01:10:00Z",
                "2026-12-15T05:00:00Z",
            ),
            used(4, "rule-revoke", "2026-12-15T02:00:00Z"),
            revoked(5, "rule-revoke", "2026-12-15T03:00:00Z"),
            used(6, "rule-old", "2026-12-15T04:00:00Z"),
            created(
                7,
                "rule-still",
                "2026-12-15T02:00:00Z",
                "2026-12-16T00:00:00Z",
            ),
        ];
        let audit = audit_standing_rules(&records, "2026-12-15T00:00:00Z", "2026-12-15T06:00:00Z")
            .expect("audit");
        assert_eq!(audit.created, 3);
        assert_eq!(audit.used, 2);
        assert_eq!(audit.expired, 1);
        assert_eq!(audit.revoked, 1);
        assert_eq!(
            audit.rule_ids,
            vec![
                "rule-expire".to_string(),
                "rule-old".to_string(),
                "rule-revoke".to_string(),
                "rule-still".to_string()
            ]
        );
        assert_eq!(audit.records, vec![2, 3, 4, 5, 6, 7]);
    }
}
