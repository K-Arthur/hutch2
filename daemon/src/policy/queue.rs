use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use hutch_policy::{Money, is_expired};

use crate::json::Json;
use crate::store::{EventType, RecordDraft, Source, Store, payload};

use super::bridge;
use super::projection::project_approvals;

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
    pub run_seq: u32,
    pub store_seq: u64,
}

impl Approval {
    pub fn is_pending(&self) -> bool {
        self.state == ApprovalState::Pending
    }

    pub fn to_json(&self) -> Json {
        let options = self
            .options
            .iter()
            .map(|option| {
                Json::object(vec![
                    ("decision", Json::string(option)),
                    ("label", Json::string(option_label(option))),
                ])
            })
            .collect();
        Json::object(vec![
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
            (
                "source",
                Json::object(vec![
                    ("backend", Json::string(&self.backend)),
                    ("source_approval_id", Json::string(&self.source_approval_id)),
                    (
                        "correlated_tool_call_id",
                        Json::from(self.correlated_tool_call_id.clone()),
                    ),
                    ("correlation", Json::string("sequence")),
                ]),
            ),
            ("options", Json::Array(options)),
            ("requested_at", Json::string(&self.requested_at)),
            ("expires_at", Json::string(&self.expires_at)),
            ("decided_at", Json::from(self.decided_at.clone())),
            ("decision", Json::from(self.decision.clone())),
            (
                "standing_rule_id",
                Json::from(self.standing_rule_id.clone()),
            ),
        ])
    }
}

fn option_label(option: &str) -> &'static str {
    match option {
        "approve_once" => "Approve once",
        "approve_class" => "Always allow this class",
        "deny" => "Deny",
        _ => "Unknown",
    }
}

pub struct ParkRequest {
    pub approval_id: String,
    pub run_id: String,
    pub session_id: Option<String>,
    pub action_class: String,
    pub action_tool: String,
    pub target_kind: String,
    pub target_value: String,
    pub command: Option<String>,
    pub summary: String,
    pub summary_truncated: bool,
    pub cost_so_far: Money,
    pub source_approval_id: String,
    pub correlated_tool_call_id: Option<String>,
    pub options: Vec<String>,
    pub requested_at: String,
    pub expires_at: String,
    pub decision_id: String,
    pub policy_reason: String,
}

pub struct PolicyQueue {
    store: Arc<Store>,
    wait_lock: Mutex<()>,
    changed: Condvar,
}

impl PolicyQueue {
    pub fn new(store: Arc<Store>) -> Self {
        Self {
            store,
            wait_lock: Mutex::new(()),
            changed: Condvar::new(),
        }
    }

    pub fn store(&self) -> &Arc<Store> {
        &self.store
    }

    pub fn enqueue(&self, request: ParkRequest) -> Result<Approval, String> {
        let options = request
            .options
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let payload = payload::approval_requested(&payload::ApprovalRequested {
            approval_id: &request.approval_id,
            source_approval_id: &request.source_approval_id,
            correlated_tool_call_id: request.correlated_tool_call_id.as_deref(),
            action_class: &request.action_class,
            action_tool: &request.action_tool,
            target_kind: &request.target_kind,
            target_value: &request.target_value,
            command: request.command.as_deref(),
            summary: &request.summary,
            summary_truncated: request.summary_truncated,
            cost_so_far: bridge::payload_money(request.cost_so_far),
            options,
            expires_at: &request.expires_at,
        });
        let mut draft = RecordDraft::new(
            EventType::ApprovalRequested,
            request.run_id.clone(),
            request.requested_at.clone(),
            Source::hutch("policy"),
            payload,
        );
        if let Some(session_id) = request.session_id {
            draft = draft.with_session(session_id);
        }
        self.store
            .append(draft)
            .map_err(|error| error.to_string())?;
        self.changed.notify_all();
        self.get(&request.approval_id)?
            .ok_or_else(|| "approval was not projected after enqueue".to_string())
    }

    pub fn get(&self, approval_id: &str) -> Result<Option<Approval>, String> {
        let records = self.store.records().map_err(|error| error.to_string())?;
        Ok(project_approvals(&records, &crate::time::now_rfc3339())
            .into_iter()
            .find(|approval| approval.id == approval_id))
    }

    pub fn all(&self, state: Option<ApprovalState>) -> Result<Vec<Approval>, String> {
        let records = self.store.records().map_err(|error| error.to_string())?;
        Ok(project_approvals(&records, &crate::time::now_rfc3339())
            .into_iter()
            .filter(|approval| state.is_none_or(|wanted| approval.state == wanted))
            .collect())
    }

    pub fn decide(
        &self,
        approval_id: &str,
        decision: &str,
        decided_by: &str,
    ) -> Result<Approval, String> {
        if !matches!(decision, "approve_once" | "approve_class" | "deny") {
            return Err(format!("unknown approval decision {decision}"));
        }
        let approval = self
            .get(approval_id)?
            .ok_or_else(|| format!("unknown approval {approval_id}"))?;
        match approval.state {
            ApprovalState::Pending => {}
            ApprovalState::Expired => {
                return Err(format!("approval {approval_id} expired; it fails closed"));
            }
            other => {
                return Err(format!(
                    "approval {approval_id} is already {}",
                    other.as_str()
                ));
            }
        }
        let now = crate::time::now_rfc3339();
        let payload = payload::approval_decided(&payload::ApprovalDecided {
            approval_id,
            decision,
            option_id: decision,
            decided_by,
            decided_at: &now,
            standing_rule_id: None,
        });
        let mut draft = RecordDraft::new(
            EventType::ApprovalDecided,
            approval.run_id.clone(),
            now.clone(),
            Source::hutch("policy"),
            payload,
        );
        if let Some(session_id) = approval.session_id.clone() {
            draft = draft.with_session(session_id);
        }
        self.store
            .append(draft)
            .map_err(|error| error.to_string())?;
        self.changed.notify_all();
        self.get(approval_id)?
            .ok_or_else(|| format!("approval {approval_id} disappeared"))
    }

    pub fn wait_for(
        &self,
        approval_id: &str,
        ttl_seconds: u32,
        shutdown: &AtomicBool,
    ) -> Result<Approval, String> {
        let deadline = Instant::now() + Duration::from_secs(u64::from(ttl_seconds));
        loop {
            let approval = self
                .get(approval_id)?
                .ok_or_else(|| format!("unknown approval {approval_id}"))?;
            if !approval.is_pending() {
                return Ok(approval);
            }
            if shutdown.load(Ordering::SeqCst) {
                self.record_state(&approval, "withdrawn", "daemon stopped")?;
                return self
                    .get(approval_id)?
                    .ok_or_else(|| format!("approval {approval_id} disappeared"));
            }
            if Instant::now() >= deadline
                || is_expired(&approval.expires_at, &crate::time::now_rfc3339())
            {
                self.record_state(&approval, "expired", "approval timeout; fail closed")?;
                return self
                    .get(approval_id)?
                    .ok_or_else(|| format!("approval {approval_id} disappeared"));
            }
            let guard = lock(&self.wait_lock);
            let _ = self.changed.wait_timeout(guard, Duration::from_millis(100));
        }
    }

    fn record_state(&self, approval: &Approval, state: &str, reason: &str) -> Result<(), String> {
        let raw = Json::object(vec![
            ("approval_id", Json::string(&approval.id)),
            ("state", Json::string(state)),
            ("reason", Json::string(reason)),
        ]);
        self.store
            .append_unmapped(&approval.run_id, "hutch:policy", reason, raw)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
