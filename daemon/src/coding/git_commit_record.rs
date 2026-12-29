//! Transcript records for a policy-gated workspace commit run.

use crate::json::Json;
use crate::store::payload::CostSummary;
use crate::store::{EventType, RecordDraft, Source};

use super::CodingWorkspace;

#[allow(clippy::too_many_arguments)]
pub(super) fn record_commit(
    service: &CodingWorkspace,
    run_id: &str,
    workspace_id: &str,
    message: &str,
    files: Option<&[String]>,
    passed: bool,
    summary: &str,
    sha: Option<String>,
) {
    let raw = Json::object(vec![
        ("artifact_kind", Json::string("coding_commit")),
        ("workspace_id", Json::string(workspace_id)),
        ("message", Json::string(message)),
        ("passed", Json::from(passed)),
        ("sha", Json::from(sha)),
        ("detail", Json::string(summary)),
        (
            "files",
            Json::Array(
                files
                    .map(|list| list.iter().map(Json::string).collect())
                    .unwrap_or_default(),
            ),
        ),
    ]);
    let _ = service
        .store
        .append_unmapped(run_id, "hutch:coding", "coding commit result", raw);
}

pub(super) fn finish_commit_run(
    service: &CodingWorkspace,
    run_id: &str,
    passed: bool,
    summary: &str,
) {
    let ended_at = crate::time::now_rfc3339();
    let payload = crate::store::payload::run_ended(
        if passed { "end_turn" } else { "error" },
        summary,
        0,
        true,
        &ended_at,
        CostSummary::unknown(),
    );
    let draft = RecordDraft::new(
        EventType::RunEnded,
        run_id,
        &ended_at,
        Source::hutch("coding"),
        payload,
    );
    let _ = service.store.append(draft);
    let _ = service.policy.withdraw_run(run_id, "commit finished");
}
