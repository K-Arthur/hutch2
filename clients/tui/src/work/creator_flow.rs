//! The plan, check and style panes of the Creator screen: the state they keep
//! and the messages that pass between the screen and the worker. Plans, checks
//! and rules are read from the daemon each time; this holds only what the
//! person has selected and the one render they are waiting on.

use super::creator_plan::{PlanCard, PlanPhase};
use super::creator_qc::QcCard;
use super::creator_style::StyleCard;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanDecision {
    ApproveDraft,
    ApproveFinal,
    Reject,
    RenderDraft,
    RenderFinal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HardNoEdit {
    Add { rule: String, severity: String },
    Remove { rule: String },
    Severity { rule: String, severity: String },
}

/// What a plan, check or style read found. A part that failed to load says so
/// in `errors`; the parts that did load are still shown.
#[derive(Clone, Debug, Default)]
pub struct PlanSnapshot {
    pub plans: Vec<PlanCard>,
    pub style: Option<StyleCard>,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum PlanOutcome {
    Notice(String),
    Rendering { job_id: String, notice: String },
    Checked { card: QcCard, notice: String },
    Style { card: StyleCard, notice: String },
}

/// The render started from a plan decision. When it completes it is checked
/// once, then forgotten.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackedJob {
    pub job_id: String,
}

#[derive(Clone, Debug, Default)]
pub struct PlanView {
    pub loaded: bool,
    pub plans: Vec<PlanCard>,
    pub plan_index: usize,
    pub row_selected: usize,
    pub style: Option<StyleCard>,
    pub rule_selected: usize,
    pub errors: Vec<String>,
    pub tracked: Option<TrackedJob>,
    pub qc: Option<QcCard>,
    pub finding_selected: usize,
    /// Opening Creator with `/studio` lands on a waiting plan, once, if the
    /// person has not already chosen a pane.
    pub land_on_waiting: bool,
}

/// What a decision key does for the plan as it stands. An approved plan can
/// only be rendered; a rejected one is done; a blocked one cannot be approved.
pub fn allowed(plan: &PlanCard, requested: PlanDecision) -> Result<PlanDecision, String> {
    use PlanDecision::{ApproveDraft, ApproveFinal, Reject, RenderDraft, RenderFinal};
    match (plan.phase, requested) {
        (PlanPhase::Rejected, _) => {
            Err("this plan was rejected: ask Studio for a new one".to_string())
        }
        (PlanPhase::Approved, ApproveDraft | RenderDraft) => Ok(RenderDraft),
        (PlanPhase::Approved, ApproveFinal | RenderFinal) => Ok(RenderFinal),
        (PlanPhase::Approved, Reject) => {
            Err("this plan is already approved: ask Studio for a new one to change it".to_string())
        }
        (PlanPhase::NeedsYou, RenderDraft | RenderFinal) => {
            Err("approve the plan first, then it can render".to_string())
        }
        (PlanPhase::NeedsYou, Reject) => Ok(Reject),
        (PlanPhase::NeedsYou, _) if plan.audit_blocked => {
            let why = plan
                .violations
                .first()
                .map_or("a hard-no rule", String::as_str);
            Err(format!(
                "blocked by your hard-no rules ({why}): change the plan first"
            ))
        }
        (PlanPhase::NeedsYou, approve) => Ok(approve),
    }
}

impl PlanView {
    pub fn current(&self) -> Option<&PlanCard> {
        self.plans.get(self.plan_index)
    }

    /// Plans waiting on the person come first, then the newest of the rest.
    pub fn apply_snapshot(&mut self, snapshot: PlanSnapshot) {
        let keep = self.current().map(|plan| plan.plan_id.clone());
        let mut plans = snapshot.plans;
        plans.sort_by_key(|plan| plan.phase != PlanPhase::NeedsYou);
        self.plan_index = keep
            .and_then(|id| plans.iter().position(|plan| plan.plan_id == id))
            .unwrap_or(0);
        self.plans = plans;
        self.style = snapshot.style;
        self.errors = snapshot.errors;
        self.loaded = true;
        self.clamp();
    }

    pub fn waiting(&self) -> bool {
        self.plans
            .iter()
            .any(|plan| plan.phase == PlanPhase::NeedsYou)
    }

    pub fn clamp(&mut self) {
        let rows = self.current().map_or(0, |plan| plan.rows().len());
        self.row_selected = self.row_selected.min(rows.saturating_sub(1));
        let rules = self.style.as_ref().map_or(0, |style| style.rules.len());
        self.rule_selected = self.rule_selected.min(rules.saturating_sub(1));
        let findings = self.qc.as_ref().map_or(0, |qc| qc.findings.len());
        self.finding_selected = self.finding_selected.min(findings.saturating_sub(1));
        self.plan_index = self.plan_index.min(self.plans.len().saturating_sub(1));
    }
}
