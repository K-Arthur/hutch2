use crate::model::RunSummary;
use crate::work::approval::ApprovalView;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Idle,
    Working,
    Waiting,
    Done,
    Failed,
}

impl Presence {
    pub fn word(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Waiting => "waiting on you",
            Self::Done => "done",
            Self::Failed => "failed",
        }
    }

    pub fn state_key(self) -> &'static str {
        match self {
            Self::Idle => "stopped",
            Self::Working => "running",
            Self::Waiting => "waiting_approval",
            Self::Done => "completed",
            Self::Failed => "failed",
        }
    }
}

pub fn presence_for(bot_id: &str, runs: &[RunSummary], approvals: &[ApprovalView]) -> Presence {
    let bot_runs: Vec<&RunSummary> = runs.iter().filter(|run| run.bot_id == bot_id).collect();
    if bot_runs.is_empty() {
        return Presence::Idle;
    }
    let waiting = approvals.iter().any(|approval| {
        approval.state == "pending" && bot_runs.iter().any(|run| run.id == approval.run_id)
    });
    if waiting {
        return Presence::Waiting;
    }
    if bot_runs.iter().any(|run| !run.terminal) {
        return Presence::Working;
    }
    match bot_runs.first().map(|run| run.state.as_str()) {
        Some("completed") => Presence::Done,
        Some("failed" | "interrupted") => Presence::Failed,
        _ => Presence::Idle,
    }
}

pub fn presence_from_state(state: &str) -> Presence {
    match state {
        "completed" => Presence::Done,
        "failed" | "interrupted" => Presence::Failed,
        "waiting_approval" => Presence::Waiting,
        "running" | "starting" | "queued" => Presence::Working,
        _ => Presence::Idle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::RunSummary;
    use crate::work::approval::ApprovalView;

    fn run(id: &str, bot_id: &str, state: &str, terminal: bool) -> RunSummary {
        RunSummary {
            id: id.into(),
            bot_id: bot_id.into(),
            state: state.into(),
            terminal,
            ..RunSummary::default()
        }
    }

    fn pending(run_id: &str) -> ApprovalView {
        ApprovalView {
            id: format!("a-{run_id}"),
            run_id: run_id.into(),
            state: "pending".into(),
            ..ApprovalView::default()
        }
    }

    #[test]
    fn five_presence_states_follow_the_store_snapshot() {
        let runs = vec![
            run("run-working", "working-bot", "running", false),
            run("run-waiting", "waiting-bot", "waiting_approval", false),
            run("run-done", "done-bot", "completed", true),
            run("run-failed", "failed-bot", "interrupted", true),
        ];
        let approvals = vec![pending("run-waiting")];
        assert_eq!(presence_for("idle-bot", &runs, &approvals), Presence::Idle);
        assert_eq!(
            presence_for("working-bot", &runs, &approvals),
            Presence::Working
        );
        assert_eq!(
            presence_for("waiting-bot", &runs, &approvals),
            Presence::Waiting
        );
        assert_eq!(presence_for("done-bot", &runs, &approvals), Presence::Done);
        assert_eq!(
            presence_for("failed-bot", &runs, &approvals),
            Presence::Failed
        );
    }

    #[test]
    fn cancelled_latest_run_is_idle_and_newest_run_wins() {
        let runs = vec![
            run("run-new", "bot", "cancelled", true),
            run("run-old", "bot", "failed", true),
        ];
        assert_eq!(presence_for("bot", &runs, &[]), Presence::Idle);
    }
}
