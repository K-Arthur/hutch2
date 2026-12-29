//! Hutch policy engine: the single decision point for proposed actions.
//!
//! The crate is pure decision logic. The daemon owns file I/O, the transcript
//! store and the ACP channel; it builds a [`PolicyRequest`], supplies the
//! profile, standing-rule and spend lookups, and calls [`check`]. The decision
//! is fail-closed: a request that cannot be evaluated is denied for a
//! consequential class and parked for a read.

mod action;
mod caps;
mod config;
mod decision;
mod engine;
mod input;
mod matching;
mod model;
mod money;
mod outcome;
mod profile;
mod rules;
mod standing;
mod targets;
mod time;

/// Current `policy.json` schema version written by setup and policy writers.
pub const POLICY_CONFIG_VERSION: &str = "1.1.0";
/// Legacy `policy.json` version used when a document omits `policy_version`.
pub const POLICY_CONFIG_LEGACY_VERSION: &str = "1.0.0";

pub use action::{
    Action, ActionClass, Actor, ActorKind, Attachment, Context, PolicyRequest, Target, TargetKind,
    Thread,
};
pub use config::{AllowEntry, Allowlists, Caps, DomainEntry, DomainGrant, PolicyConfig};
pub use decision::{
    ApprovalOption, ApprovalRequirement, Decision, EffectiveProfile, MatchedRule, MatchedRuleKind,
    PolicyDecision, ProfileTier, ReasonCode, Receipt, Scope, ScopeKind,
};
pub use engine::check;
pub use input::{CheckInput, IntentCheck, SpendSnapshot};
pub use money::{Money, MoneyBasis, pico_to_usd};
pub use profile::{PermissionProfile, ProfileLookup, Tiers};
pub use standing::{
    RuleLookup, RuleState, SendException, StandingRule, class_can_have_standing_rule, scope_covers,
};
pub use time::is_expired;
