use serde::Deserialize;
use serde_json::{Value, json};

use crate::model::Cost;
use crate::work::time::{countdown, is_expired, rfc3339_after, short_date, short_time};

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ApprovalOption {
    #[serde(default)]
    pub decision: String,
    #[serde(default)]
    pub label: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ApprovalAction {
    #[serde(default)]
    pub class: String,
    #[serde(default)]
    pub tool: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ApprovalTarget {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub display: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ApprovalSource {
    #[serde(default)]
    pub backend: String,
    #[serde(default)]
    pub source_approval_id: String,
    #[serde(default)]
    pub correlated_tool_call_id: Option<String>,
    #[serde(default)]
    pub correlation: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ComputerTarget {
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub url: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ComputerScreenshot {
    #[serde(default)]
    pub artifact_id: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub expires_at: String,
    #[serde(default)]
    pub redacted: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct ComputerApproval {
    #[serde(default)]
    pub sentence: String,
    #[serde(default)]
    pub class: String,
    #[serde(default)]
    pub actor: String,
    #[serde(default)]
    pub intent: String,
    #[serde(default)]
    pub target: ComputerTarget,
    #[serde(default, rename = "box")]
    pub box_rect: Option<Value>,
    #[serde(default)]
    pub screenshot: Option<ComputerScreenshot>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct ApprovalView {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub run_id: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub action: ApprovalAction,
    #[serde(default)]
    pub target: ApprovalTarget,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub summary_truncated: bool,
    #[serde(default)]
    pub cost_so_far: Cost,
    #[serde(default)]
    pub source: ApprovalSource,
    #[serde(default)]
    pub options: Vec<ApprovalOption>,
    #[serde(default)]
    pub requested_at: String,
    #[serde(default)]
    pub expires_at: String,
    #[serde(default)]
    pub decided_at: Option<String>,
    #[serde(default)]
    pub decision: Option<String>,
    #[serde(default)]
    pub standing_rule_id: Option<String>,
    #[serde(default)]
    pub policy_reason: Option<String>,
    #[serde(default)]
    pub decision_id: Option<String>,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub computer: Option<ComputerApproval>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct PolicyView {
    #[serde(default)]
    pub decision_id: String,
    #[serde(default)]
    pub decision: String,
    #[serde(default)]
    pub reason_code: String,
    #[serde(default)]
    pub explanation: String,
    #[serde(default)]
    pub matched_rule: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: &'static str,
    pub text: &'static str,
}

impl ApprovalView {
    pub fn is_pending(&self) -> bool {
        self.state == "pending"
    }

    pub fn is_decidable(&self, now: i64) -> bool {
        self.is_pending() && !is_expired(&self.expires_at, now)
    }

    pub fn has_option(&self, decision: &str) -> bool {
        self.options
            .iter()
            .any(|option| option.decision == decision)
    }

    pub fn is_computer(&self) -> bool {
        self.kind == "computer" || self.computer.is_some()
    }

    pub fn screenshot_available(&self) -> bool {
        self.computer
            .as_ref()
            .and_then(|computer| computer.screenshot.as_ref())
            .is_some()
    }

    pub fn allow_run_offered(&self) -> bool {
        self.is_computer()
            && self.has_option("allow_run")
            && !matches!(
                self.action.class.as_str(),
                "pay" | "sign" | "delete" | "send"
            )
    }

    pub fn approve_class_offered(&self) -> bool {
        !self.is_computer()
            && self.has_option("approve_class")
            && !matches!(
                self.action.class.as_str(),
                "pay" | "sign" | "delete" | "send"
            )
    }

    pub fn barred_refusal(&self) -> Option<Refusal> {
        match self.action.class.as_str() {
            "pay" | "sign" | "delete" => Some(Refusal {
                code: "denied_barred_class",
                text: "is a barred class; no standing rule may authorise it",
            }),
            "send" => Some(Refusal {
                code: "denied_send_not_reply",
                text: "no standing rule may authorise a new send or a changed recipient set",
            }),
            _ => None,
        }
    }

    pub fn action_title(&self) -> String {
        if let Some(computer) = &self.computer
            && !computer.sentence.trim().is_empty()
        {
            return computer.sentence.clone();
        }
        let target = if !self.target.value.is_empty() {
            self.target.value.as_str()
        } else if let Some(command) = &self.command {
            command.as_str()
        } else {
            self.summary.as_str()
        };
        let subject = if target.is_empty() {
            self.action.tool.as_str()
        } else {
            target
        };
        let phrase = match self.action.class.as_str() {
            "delete" => format!("Delete {subject}"),
            "execute" => format!("Run {subject}"),
            "write" => format!("Write {subject}"),
            "read" => format!("Read {subject}"),
            "send" => format!("Send to {subject}"),
            "network" => format!("Request {subject}"),
            "pay" => format!("Pay {subject}"),
            "sign" => format!("Sign {subject}"),
            "install" => format!("Install {subject}"),
            "configure" => format!("Configure {subject}"),
            "" if !self.action.tool.is_empty() => {
                format!("Use {} on {subject}", self.action.tool)
            }
            other => format!("{other} {subject}"),
        };
        phrase.trim().to_string()
    }

    pub fn detail_line(&self) -> String {
        let target = if !self.target.value.is_empty() {
            format!("{} {}", self.target.kind, self.target.value)
        } else if let Some(command) = &self.command {
            format!("command {command}")
        } else {
            self.summary.clone()
        };
        format!("{} · {}", self.action.tool, target.trim())
    }

    pub fn cost_text(&self) -> String {
        if !self.cost_so_far.known {
            return "unknown".to_string();
        }
        match self.cost_so_far.amount_usd {
            Some(amount) => format!("${amount:.4}"),
            None => "unknown".to_string(),
        }
    }

    pub fn expiry_text(&self, now: i64) -> String {
        if is_expired(&self.expires_at, now) {
            "expired".to_string()
        } else {
            format!("expires in {}", countdown(&self.expires_at, now))
        }
    }

    pub fn expiry_date(&self) -> String {
        short_date(&self.expires_at)
    }

    pub fn requested_short(&self) -> String {
        short_time(&self.requested_at)
    }

    pub fn state_word(&self, now: i64) -> &'static str {
        if self.state == "pending" && is_expired(&self.expires_at, now) {
            return "expired";
        }
        match self.state.as_str() {
            "pending" => "waiting on you",
            "approved" => "approved",
            "denied" => "denied",
            "expired" => "expired",
            "withdrawn" => "withdrawn",
            _ => "unknown",
        }
    }
}

impl PolicyView {
    pub fn from_payload(payload: &Value) -> Option<Self> {
        let decision = payload.get("decision")?;
        let matched = decision.get("matched_rule");
        let kind = matched
            .and_then(|rule| rule.get("kind"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let id = matched
            .and_then(|rule| rule.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let matched_rule = match (kind.is_empty(), id.is_empty()) {
            (false, false) => format!("{kind} {id}"),
            (false, true) => kind.to_string(),
            (true, false) => id.to_string(),
            (true, true) => "unrecorded".to_string(),
        };
        Some(Self {
            decision_id: decision
                .get("decision_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            decision: decision
                .get("decision")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            reason_code: decision
                .get("reason_code")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            explanation: decision
                .get("explanation")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            matched_rule,
        })
    }
}

pub fn why_text(approval: &ApprovalView, policy: Option<&PolicyView>) -> String {
    if let Some(policy) = policy {
        let code = if policy.reason_code.is_empty() {
            approval
                .policy_reason
                .clone()
                .unwrap_or_else(|| "reason unrecorded".to_string())
        } else {
            policy.reason_code.clone()
        };
        if policy.explanation.is_empty() {
            format!("{code} — no explanation recorded in the policy record")
        } else {
            format!("{code} — {}", policy.explanation)
        }
    } else if let Some(code) = &approval.policy_reason {
        format!("{code} — policy explanation not in the fetched run detail")
    } else {
        "not recorded in the store: no policy_reason or policy.decision record".to_string()
    }
}

pub fn decision_body(approval: &ApprovalView, decision: &str) -> Value {
    if decision != "approve_class" {
        return json!({ "decision": decision });
    }
    json!({
        "decision": "approve_class",
        "standing_rule": {
            "action_class": approval.action.class,
            "scope_kind": "action_class",
            "scope_value": approval.action.class,
            "expires_at": rfc3339_after(7 * 24 * 3_600),
            "max_uses": 100
        }
    })
}

#[cfg(test)]
mod tests;
