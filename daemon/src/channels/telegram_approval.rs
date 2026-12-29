//! Sends and reconciles inline Telegram prompts for pending approvals.
//!
//! The worker is event-driven: it wakes on approval-store notifications and
//! falls back to a bounded reconcile tick so expiry, restart and missed wakes
//! still converge. Prompts are one-time only; persistent grants are never
//! offered here.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::channel::ChannelState;
use crate::json::Json;
use crate::policy::{Approval, ApprovalState};

use super::approval_prompt;
use super::config::TelegramSettings;
use super::prompts::{self, PromptRecord};
use super::telegram_api::{TelegramApi, TelegramError};

const RECONCILE_TICK: Duration = Duration::from_millis(500);
const MAX_BACKOFF_SECS: u64 = 60;

struct Failure {
    attempts: u32,
    next_at: Instant,
}

pub struct ApprovalWorker {
    state: Arc<ChannelState>,
    api: Arc<TelegramApi>,
    paired_user_id: String,
    chat_id: String,
    failures: HashMap<String, Failure>,
}

pub fn spawn(
    state: Arc<ChannelState>,
    api: Arc<TelegramApi>,
    settings: &TelegramSettings,
) -> Option<JoinHandle<()>> {
    let chat_id = settings.chat_id.clone()?;
    if !settings.approval_alerts || settings.paired_user_id.trim().is_empty() {
        return None;
    }
    let worker = ApprovalWorker {
        state,
        api,
        paired_user_id: settings.paired_user_id.trim().to_string(),
        chat_id,
        failures: HashMap::new(),
    };
    Some(thread::spawn(move || worker.run()))
}

impl ApprovalWorker {
    fn run(mut self) {
        while !self.stopped() {
            if let Err(error) = self.sync_once() {
                eprintln!("hutch telegram approvals: {}", self.api.redact(&error));
            }
            let seen = self.state.agent_gate.approval_generation();
            self.state
                .agent_gate
                .wait_for_any_approval_change(seen, RECONCILE_TICK);
        }
    }

    fn stopped(&self) -> bool {
        self.state.stop.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn sync_once(&mut self) -> Result<(), String> {
        let records = self
            .state
            .store
            .records()
            .map_err(|error| error.to_string())?;
        let sent = prompts::sent_prompts(&records);
        let updated = prompts::updated_markers(&records);
        let approvals = self.state.agent_gate.approvals(None)?;
        self.prune_failures(&sent, &updated, &approvals);
        self.reconcile_sent(&sent, &updated, &approvals);
        self.send_missing(&sent, &approvals);
        Ok(())
    }

    fn prune_failures(
        &mut self,
        sent: &[PromptRecord],
        updated: &HashSet<(String, String)>,
        approvals: &[Approval],
    ) {
        let mut live: HashSet<String> = approvals
            .iter()
            .filter(|approval| approval.is_pending())
            .map(|approval| approval.id.clone())
            .collect();
        for prompt in sent {
            if !updated.contains(&(prompt.approval_id.clone(), prompt.message_id.clone())) {
                live.insert(edit_failure_key(prompt));
            }
        }
        self.failures.retain(|key, _| live.contains(key));
    }

    fn reconcile_sent(
        &mut self,
        sent: &[PromptRecord],
        updated: &HashSet<(String, String)>,
        approvals: &[Approval],
    ) {
        for prompt in sent {
            if updated.contains(&(prompt.approval_id.clone(), prompt.message_id.clone())) {
                continue;
            }
            let approval = approvals
                .iter()
                .find(|approval| approval.id == prompt.approval_id);
            if approval.is_some_and(|approval| approval.is_pending()) {
                continue;
            }
            let key = edit_failure_key(prompt);
            if self.backing_off(&key) {
                continue;
            }
            let text = match approval {
                Some(approval) => approval_prompt::render_settled(approval),
                None => "This approval is no longer available. Nothing ran.".to_string(),
            };
            let outcome = approval
                .map(|approval| approval.state.as_str())
                .unwrap_or("missing");
            if let Err(error) =
                self.api
                    .edit_message_text(&prompt.chat_id, &prompt.message_id, &text)
            {
                eprintln!(
                    "hutch telegram approvals: cannot update prompt {}: {}",
                    prompt.approval_id,
                    self.api.redact(&error.message)
                );
                self.note_failure(&key, error.retry_after);
                continue;
            }
            self.failures.remove(&key);
            if let Err(error) = prompts::record_prompt_updated(&self.state.store, prompt, outcome) {
                eprintln!("hutch telegram approvals: {error}");
            }
        }
    }

    fn send_missing(&mut self, sent: &[PromptRecord], approvals: &[Approval]) {
        for approval in approvals {
            if !self.eligible(approval) || self.has_sent(sent, &approval.id) {
                continue;
            }
            if self.backing_off(&approval.id) {
                continue;
            }
            if let Err(error) = self.send_prompt(approval) {
                eprintln!(
                    "hutch telegram approvals: prompt for {} not sent: {}",
                    approval.id,
                    self.api.redact(&error.message)
                );
                self.note_failure(&approval.id, error.retry_after);
                continue;
            }
            self.failures.remove(&approval.id);
        }
    }

    fn eligible(&self, approval: &Approval) -> bool {
        approval.is_pending()
            && !approval.is_proposal()
            && !approval.is_proof()
            && self.paired_user_id_matches()
            && !self.state.agent_gate.is_private_run(&approval.run_id)
    }

    fn paired_user_id_matches(&self) -> bool {
        !self.paired_user_id.is_empty() && !self.chat_id.is_empty()
    }

    fn has_sent(&self, sent: &[PromptRecord], approval_id: &str) -> bool {
        sent.iter().any(|prompt| prompt.approval_id == approval_id)
    }

    fn backing_off(&self, approval_id: &str) -> bool {
        self.failures
            .get(approval_id)
            .is_some_and(|failure| Instant::now() < failure.next_at)
    }

    fn note_failure(&mut self, approval_id: &str, retry_after: Option<u64>) {
        let attempts = self
            .failures
            .get(approval_id)
            .map(|failure| failure.attempts.saturating_add(1))
            .unwrap_or(1);
        let backoff = retry_after
            .unwrap_or_else(|| 1u64 << attempts.min(6))
            .clamp(1, MAX_BACKOFF_SECS);
        self.failures.insert(
            approval_id.to_string(),
            Failure {
                attempts,
                next_at: Instant::now() + Duration::from_secs(backoff),
            },
        );
    }

    fn send_prompt(&self, approval: &Approval) -> Result<(), TelegramError> {
        let token = approval_prompt::callback_token()
            .map_err(|message| TelegramError::other(&self.api, message))?;
        let text = approval_prompt::render_prompt(approval);
        let markup = approval_prompt::inline_keyboard(&token);
        let result = self.api.send_message(&self.chat_id, &text, Some(&markup))?;
        let message_id = result
            .get("message_id")
            .and_then(json_id)
            .ok_or_else(|| TelegramError::other(&self.api, "sendMessage returned no message_id"))?;
        let prompt = PromptRecord {
            run_id: approval.run_id.clone(),
            approval_id: approval.id.clone(),
            token,
            chat_id: self.chat_id.clone(),
            message_id,
            offered_actions: vec!["approve".to_string(), "deny".to_string()],
        };
        prompts::record_prompt_sent(&self.state.store, &prompt)
            .map_err(|message| TelegramError::other(&self.api, message))?;
        self.settle_if_raced(approval, &prompt);
        Ok(())
    }

    /// If a desktop or phone decision lands between listing and sending, the
    /// freshly sent prompt is edited immediately to remove its keyboard.
    fn settle_if_raced(&self, approval: &Approval, prompt: &PromptRecord) {
        let Ok(Some(current)) = self.state.agent_gate.approval(&approval.id) else {
            return;
        };
        if current.state == ApprovalState::Pending {
            return;
        }
        let text = approval_prompt::render_settled(&current);
        if let Err(error) = self
            .api
            .edit_message_text(&prompt.chat_id, &prompt.message_id, &text)
        {
            eprintln!(
                "hutch telegram approvals: cannot update raced prompt {}: {}",
                prompt.approval_id,
                self.api.redact(&error.message)
            );
            return;
        }
        let _ = prompts::record_prompt_updated(&self.state.store, prompt, current.state.as_str());
    }
}

fn edit_failure_key(prompt: &PromptRecord) -> String {
    format!("edit:{}:{}", prompt.chat_id, prompt.message_id)
}

fn json_id(value: &Json) -> Option<String> {
    match value {
        Json::String(text) if !text.is_empty() => Some(text.clone()),
        Json::Int(number) => Some(number.to_string()),
        _ => None,
    }
}
