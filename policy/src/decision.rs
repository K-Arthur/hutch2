#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny,
    Park,
}

impl Decision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Deny => "deny",
            Self::Park => "park",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReasonCode {
    AllowedByPermissionProfile,
    AllowedByStandingRule,
    AllowedByAllowlist,
    AllowedReadOnly,
    AllowedWithinCap,
    ParkNewConsequentialAction,
    ParkOutsideStandingScope,
    ParkScopeMismatch,
    ParkCostUnknown,
    ParkIntentMismatch,
    ParkRequiresUserChoice,
    ParkPolicyUnavailable,
    DeniedBarredClass,
    DeniedPermissionTier,
    DeniedCapExceeded,
    DeniedStandingRuleExpired,
    DeniedStandingRuleExhausted,
    DeniedStandingRuleRevoked,
    DeniedOutsideWorkspace,
    DeniedUnknownCost,
    DeniedPolicyUnavailable,
    DeniedInvalidRequest,
    DeniedSendNotReply,
    DeniedAttachmentInReply,
}

impl ReasonCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AllowedByPermissionProfile => "allowed_by_permission_profile",
            Self::AllowedByStandingRule => "allowed_by_standing_rule",
            Self::AllowedByAllowlist => "allowed_by_allowlist",
            Self::AllowedReadOnly => "allowed_read_only",
            Self::AllowedWithinCap => "allowed_within_cap",
            Self::ParkNewConsequentialAction => "park_new_consequential_action",
            Self::ParkOutsideStandingScope => "park_outside_standing_scope",
            Self::ParkScopeMismatch => "park_scope_mismatch",
            Self::ParkCostUnknown => "park_cost_unknown",
            Self::ParkIntentMismatch => "park_intent_mismatch",
            Self::ParkRequiresUserChoice => "park_requires_user_choice",
            Self::ParkPolicyUnavailable => "park_policy_unavailable",
            Self::DeniedBarredClass => "denied_barred_class",
            Self::DeniedPermissionTier => "denied_permission_tier",
            Self::DeniedCapExceeded => "denied_cap_exceeded",
            Self::DeniedStandingRuleExpired => "denied_standing_rule_expired",
            Self::DeniedStandingRuleExhausted => "denied_standing_rule_exhausted",
            Self::DeniedStandingRuleRevoked => "denied_standing_rule_revoked",
            Self::DeniedOutsideWorkspace => "denied_outside_workspace",
            Self::DeniedUnknownCost => "denied_unknown_cost",
            Self::DeniedPolicyUnavailable => "denied_policy_unavailable",
            Self::DeniedInvalidRequest => "denied_invalid_request",
            Self::DeniedSendNotReply => "denied_send_not_reply",
            Self::DeniedAttachmentInReply => "denied_attachment_in_reply",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchedRuleKind {
    PermissionProfile,
    StandingRule,
    Allowlist,
    Cap,
    BarredClass,
    FailClosed,
}

impl MatchedRuleKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PermissionProfile => "permission_profile",
            Self::StandingRule => "standing_rule",
            Self::Allowlist => "allowlist",
            Self::Cap => "cap",
            Self::BarredClass => "barred_class",
            Self::FailClosed => "fail_closed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeKind {
    App,
    Path,
    Domain,
    Sender,
    ActionClass,
    Bot,
    Run,
}

impl ScopeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Path => "path",
            Self::Domain => "domain",
            Self::Sender => "sender",
            Self::ActionClass => "action_class",
            Self::Bot => "bot",
            Self::Run => "run",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub kind: ScopeKind,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchedRule {
    pub kind: MatchedRuleKind,
    pub id: Option<String>,
    pub scope: Option<Scope>,
}

impl MatchedRule {
    pub fn new(kind: MatchedRuleKind) -> Self {
        Self {
            kind,
            id: None,
            scope: None,
        }
    }

    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn with_scope(mut self, scope: Scope) -> Self {
        self.scope = Some(scope);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalOption {
    ApproveOnce,
    ApproveClass,
    Deny,
}

impl ApprovalOption {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ApproveOnce => "approve_once",
            Self::ApproveClass => "approve_class",
            Self::Deny => "deny",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalRequirement {
    pub required: bool,
    pub options: Vec<ApprovalOption>,
    pub expires_at: String,
    pub park_ttl_seconds: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileTier {
    ReadsFreely,
    WritesWithApproval,
    AlwaysParked,
    NeverAllowed,
}

impl ProfileTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadsFreely => "reads_freely",
            Self::WritesWithApproval => "writes_with_approval",
            Self::AlwaysParked => "always_parked",
            Self::NeverAllowed => "never_allowed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectiveProfile {
    pub tier: ProfileTier,
    pub narrows_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub recorded: bool,
    pub event_id: Option<String>,
}

impl Receipt {
    pub fn pending() -> Self {
        Self {
            recorded: false,
            event_id: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PolicyDecision {
    pub decision_id: String,
    pub request_id: String,
    pub decision: Decision,
    pub reason_code: ReasonCode,
    pub explanation: String,
    pub decided_at: String,
    pub policy_version: String,
    pub matched_rule: MatchedRule,
    pub approval: Option<ApprovalRequirement>,
    pub effective_profile: Option<EffectiveProfile>,
    pub receipt: Receipt,
}

impl PolicyDecision {
    pub fn is_allow(&self) -> bool {
        self.decision == Decision::Allow
    }
}
