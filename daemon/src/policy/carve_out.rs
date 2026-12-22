//! Belt-and-braces refusals inside tool and approval execution paths.
//!
//! The policy gate is the first line of defence. These checks re-derive the
//! refusals that matter most at the point of execution, so a permissive gate
//! configuration or a single gate change cannot waive them: pay, sign and
//! delete are never executed by a tool path, and private runs never write
//! memory/proposals, create standing rules, or push.

use hutch_policy::ActionClass;

/// Classes that a tool execution path always refuses, even when the policy
/// gate returns allow or an approval was decided.
pub const SENSITIVE_CLASSES: [ActionClass; 3] =
    [ActionClass::Pay, ActionClass::Sign, ActionClass::Delete];

/// The refusal reason for a sensitive class, if `class` is one.
pub fn sensitive_class_refusal(class: ActionClass) -> Option<&'static str> {
    SENSITIVE_CLASSES.contains(&class).then_some(
        "this is a sensitive action class (pay, sign, delete); the tool path refuses it even when the policy gate allows it",
    )
}

/// Private run ids use a fixed prefix so execution paths without the private
/// registry can still re-check the refusal.
pub fn is_private_run_id(run_id: &str) -> bool {
    run_id.starts_with("private-")
}

/// The refusal reason for a private run or private approval id, if any.
pub fn private_refusal(run_id: &str) -> Option<&'static str> {
    is_private_run_id(run_id)
        .then_some("a private run's content is never written to records or standing rules")
}

/// The refusal reason for a standing rule/class decision on a private
/// approval, if any.
pub fn private_approval_refusal(
    approval_id: &str,
    decision: &str,
    rule_present: bool,
) -> Option<&'static str> {
    let private = approval_id.starts_with("private-approval-") || is_private_run_id(approval_id);
    (private && (decision == "approve_class" || rule_present))
        .then_some("a standing rule would outlive a private run; approve once or deny")
}
