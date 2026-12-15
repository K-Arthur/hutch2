use crate::json::Json;
use crate::policy::ApprovalState;

pub(crate) fn build(records: &[Json], prepared_at: &str) -> (Vec<Json>, Vec<Json>) {
    let mut lines = Vec::new();
    let mut priorities = Vec::new();
    for approval in crate::policy::project_approvals(records, prepared_at) {
        if approval.state != ApprovalState::Pending {
            continue;
        }
        let href = format!("#/approvals?approval={}", approval.id);
        let source = Json::object(vec![
            ("kind", Json::string("approval")),
            ("id", Json::string(&approval.id)),
            ("run_id", Json::string(&approval.run_id)),
            ("store_seq", Json::from(approval.store_seq)),
            ("action_class", Json::string(&approval.action_class)),
            ("action_tool", Json::string(&approval.action_tool)),
            ("target_kind", Json::string(&approval.target_kind)),
            ("target_value", Json::string(&approval.target_value)),
            ("summary", Json::string(&approval.summary)),
            ("requested_at", Json::string(&approval.requested_at)),
            ("expires_at", Json::string(&approval.expires_at)),
            ("policy_reason", Json::from(approval.policy_reason.clone())),
            ("href", Json::string(href)),
        ]);
        let text = format!(
            "Waiting approval {}: {} ({} on {}).",
            approval.id, approval.summary, approval.action_class, approval.target_value
        );
        let line = super::line(
            format!("approval:{}", approval.id),
            "approval",
            text,
            source,
        );
        priorities.push(super::priority_line(&line, "approval"));
        lines.push(line);
    }
    (lines, priorities)
}
