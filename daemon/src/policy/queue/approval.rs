use hutch_policy::Money;

use crate::json::Json;

use super::super::bridge;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalState {
    Pending,
    Approved,
    Denied,
    Expired,
    Withdrawn,
}

impl ApprovalState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Denied => "denied",
            Self::Expired => "expired",
            Self::Withdrawn => "withdrawn",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "approved" => Some(Self::Approved),
            "denied" => Some(Self::Denied),
            "expired" => Some(Self::Expired),
            "withdrawn" => Some(Self::Withdrawn),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Approval {
    pub id: String,
    pub run_id: String,
    pub session_id: Option<String>,
    pub state: ApprovalState,
    pub action_class: String,
    pub action_tool: String,
    pub target_kind: String,
    pub target_value: String,
    pub command: Option<String>,
    pub summary: String,
    pub summary_truncated: bool,
    pub cost_so_far: Money,
    pub backend: String,
    pub source_approval_id: String,
    pub correlated_tool_call_id: Option<String>,
    pub options: Vec<String>,
    pub requested_at: String,
    pub expires_at: String,
    pub decided_at: Option<String>,
    pub decided_by: Option<String>,
    pub decision: Option<String>,
    pub standing_rule_id: Option<String>,
    pub policy_reason: Option<String>,
    pub decision_id: Option<String>,
    pub intent_flag: Option<String>,
    /// `Some("computer")` for a browser approval with a page picture.
    pub kind: Option<String>,
    /// The C1/C3 computer payload (sentence, target, box, screenshot metadata).
    pub computer: Option<Json>,
    pub run_seq: u32,
    pub store_seq: u64,
}

impl Approval {
    pub fn is_pending(&self) -> bool {
        self.state == ApprovalState::Pending
    }

    /// Proposal approvals outlive the run that proposed them: the run has
    /// usually already completed when a skill or memory proposal parks.
    pub fn is_proposal(&self) -> bool {
        self.action_tool.starts_with("proposal.")
    }

    /// A push proof approval has no backend run: it is minted by the proof
    /// trigger only to exercise the notification and phone-decision loop, and
    /// expires by its own TTL.
    pub fn is_proof(&self) -> bool {
        self.action_tool == "push.proof"
    }

    /// Approvals that are not bound to a live backend run are reconciled by
    /// expiry only, never withdrawn because a run is missing or ended.
    pub fn outlives_run(&self) -> bool {
        self.is_proposal() || self.is_proof()
    }

    pub fn is_computer(&self) -> bool {
        self.kind.as_deref() == Some("computer")
    }

    fn options_json(&self) -> Json {
        Json::Array(
            self.options
                .iter()
                .map(|option| {
                    Json::object(vec![
                        ("decision", Json::string(option)),
                        (
                            "label",
                            Json::string(option_label(
                                option,
                                self.kind.as_deref(),
                                &self.action_class,
                            )),
                        ),
                    ])
                })
                .collect(),
        )
    }

    fn source_json(&self) -> Json {
        Json::object(vec![
            ("backend", Json::string(&self.backend)),
            ("source_approval_id", Json::string(&self.source_approval_id)),
            (
                "correlated_tool_call_id",
                Json::from(self.correlated_tool_call_id.clone()),
            ),
            ("correlation", Json::string("sequence")),
        ])
    }

    pub fn to_json(&self) -> Json {
        let mut fields = vec![
            ("id", Json::string(&self.id)),
            ("run_id", Json::string(&self.run_id)),
            ("state", Json::string(self.state.as_str())),
            (
                "action",
                Json::object(vec![
                    ("class", Json::string(&self.action_class)),
                    ("tool", Json::string(&self.action_tool)),
                ]),
            ),
            (
                "target",
                Json::object(vec![
                    ("kind", Json::string(&self.target_kind)),
                    ("value", Json::string(&self.target_value)),
                ]),
            ),
            ("command", Json::from(self.command.clone())),
            ("summary", Json::string(&self.summary)),
            ("summary_truncated", Json::from(self.summary_truncated)),
            ("cost_so_far", bridge::money_json(self.cost_so_far)),
            ("source", self.source_json()),
            ("options", self.options_json()),
            ("requested_at", Json::string(&self.requested_at)),
            ("expires_at", Json::string(&self.expires_at)),
            ("decided_at", Json::from(self.decided_at.clone())),
            ("decided_by", Json::from(self.decided_by.clone())),
            ("decision", Json::from(self.decision.clone())),
            (
                "standing_rule_id",
                Json::from(self.standing_rule_id.clone()),
            ),
            ("policy_reason", Json::from(self.policy_reason.clone())),
            ("decision_id", Json::from(self.decision_id.clone())),
            ("intent_flag", Json::from(self.intent_flag.clone())),
        ];
        if let Some(kind) = &self.kind {
            fields.push(("kind", Json::string(kind)));
        }
        if let Some(computer) = &self.computer {
            fields.push(("computer", computer.clone()));
        }
        Json::object(fields)
    }
}

fn option_label(option: &str, kind: Option<&str>, class: &str) -> &'static str {
    if kind == Some("computer") {
        return match option {
            "approve_once" if class == "send" => "Send once",
            "approve_once" => "Allow once",
            "allow_run" => "Allow on this site for this run",
            "deny" => "Deny",
            _ => "Unknown",
        };
    }
    match option {
        "approve_once" => "Approve once",
        "approve_class" => "Always allow this class",
        "deny" => "Deny",
        _ => "Unknown",
    }
}
