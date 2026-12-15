use crate::json::Json;

use super::BriefWindow;

pub(crate) fn build(records: &[Json], window: &BriefWindow) -> Result<Json, String> {
    let start = crate::scheduler::format_utc(window.start_epoch);
    let end = crate::scheduler::format_utc(window.end_epoch);
    let audit = crate::policy::audit_standing_rules(records, &start, &end)?;
    let text = format!(
        "Standing rules in the last 24 hours: {} created, {} used, {} expired, {} revoked.",
        audit.created, audit.used, audit.expired, audit.revoked
    );
    let source = Json::object(vec![
        ("kind", Json::string("standing_rule")),
        ("id", Json::string(format!("standing-rules:{start}..{end}"))),
        (
            "rule_ids",
            Json::Array(audit.rule_ids.iter().cloned().map(Json::string).collect()),
        ),
        (
            "records",
            Json::Array(audit.records.iter().copied().map(Json::from).collect()),
        ),
        ("window_start", Json::string(&start)),
        ("window_end", Json::string(&end)),
    ]);
    let counts = Json::object(vec![
        ("created", Json::from(audit.created)),
        ("used", Json::from(audit.used)),
        ("expired", Json::from(audit.expired)),
        ("revoked", Json::from(audit.revoked)),
    ]);
    Ok(Json::object(vec![
        (
            "line_id",
            Json::string(format!("standing-rule-audit:{}", window.scheduled_for)),
        ),
        ("kind", Json::string("standing_rule_audit")),
        ("text", Json::string(text)),
        ("counts", counts),
        ("source", source),
    ]))
}
