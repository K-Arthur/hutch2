mod replay;
mod spec;

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use hutch_policy::{ActionClass, PolicyRequest, RuleState, ScopeKind, StandingRule};

use crate::json::Json;
use crate::time::{now_rfc3339, unix_millis};

use replay::replay;
use spec::{MAX_USES, created_event, edited_event, parse_scope_kind, validate};

pub use spec::{RuleError, RulePatch, RuleSpec, RuleView, SendExceptionSpec};

pub struct RuleStore {
    path: PathBuf,
    inner: Mutex<Inner>,
}

pub(super) struct Inner {
    pub(super) rules: BTreeMap<String, RuleView>,
    pub(super) counter: u64,
}

impl RuleStore {
    pub fn open(app_data: &Path) -> Result<Self, String> {
        let path = app_data.join("policy").join("standing_rules.jsonl");
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("create {}: {error}", parent.display()))?;
        }
        let mut inner = Inner {
            rules: BTreeMap::new(),
            counter: 1,
        };
        match fs::read_to_string(&path) {
            Ok(text) => replay(&text, &mut inner)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("read {}: {error}", path.display())),
        }
        inner.counter = inner.rules.len() as u64 + 1;
        Ok(Self {
            path,
            inner: Mutex::new(inner),
        })
    }

    pub fn create(&self, spec: &RuleSpec, created_by: &str) -> Result<RuleView, RuleError> {
        let now = now_rfc3339();
        let (action_class, scope, send_exception) = match validate(spec, &now) {
            Ok(parts) => parts,
            Err(error) => {
                self.record_refusal(spec, &error, &now)
                    .map_err(|message| RuleError::new("invalid_standing_rule", message))?;
                return Err(error);
            }
        };
        let view = RuleView {
            id: self.next_id(),
            action_class,
            scope,
            expires_at: spec.expires_at.clone(),
            max_uses: spec.max_uses,
            uses_used: 0,
            state: RuleState::Active,
            send_exception,
            created_at: now.clone(),
            updated_at: now.clone(),
            revoked_at: None,
        };
        self.append(&created_event(&view, spec, created_by, &now))
            .map_err(|message| RuleError::new("invalid_standing_rule", message))?;
        lock(&self.inner)
            .rules
            .insert(view.id.clone(), view.clone());
        Ok(view)
    }

    pub fn edit(
        &self,
        id: &str,
        patch: &RulePatch,
        edited_by: &str,
    ) -> Result<RuleView, RuleError> {
        let mut inner = lock(&self.inner);
        let current =
            inner.rules.get(id).cloned().ok_or_else(|| {
                RuleError::new("unknown_standing_rule", format!("unknown rule {id}"))
            })?;
        if current.state == RuleState::Revoked {
            return Err(RuleError::new(
                "denied_standing_rule_revoked",
                format!("rule {id} is revoked and cannot be edited"),
            ));
        }
        let now = now_rfc3339();
        let mut next = current;
        if let Some(kind) = &patch.scope_kind {
            next.scope.kind = parse_scope_kind(kind)?;
        }
        if let Some(value) = &patch.scope_value {
            if value.is_empty() {
                return Err(RuleError::new(
                    "invalid_standing_rule",
                    "scope_value must not be empty",
                ));
            }
            next.scope.value = value.clone();
        }
        if next.action_class == ActionClass::Send && next.scope.kind != ScopeKind::Sender {
            return Err(RuleError::new(
                "denied_send_not_reply",
                "a send rule must stay bound to one thread recipient",
            ));
        }
        if let Some(expires_at) = &patch.expires_at {
            next.expires_at = expires_at.clone();
        }
        if let Some(max_uses) = patch.max_uses {
            if !(1..=MAX_USES).contains(&max_uses) {
                return Err(RuleError::new(
                    "invalid_standing_rule",
                    format!("max_uses must be between 1 and {MAX_USES}"),
                ));
            }
            next.max_uses = max_uses;
        }
        next.updated_at = now.clone();
        let event = edited_event(&next, patch, edited_by, &now);
        self.append(&event)
            .map_err(|message| RuleError::new("invalid_standing_rule", message))?;
        inner.rules.insert(id.to_string(), next.clone());
        Ok(next)
    }

    pub fn revoke(&self, id: &str, revoked_by: &str) -> Result<RuleView, RuleError> {
        let mut inner = lock(&self.inner);
        let current =
            inner.rules.get(id).cloned().ok_or_else(|| {
                RuleError::new("unknown_standing_rule", format!("unknown rule {id}"))
            })?;
        if current.state == RuleState::Revoked {
            return Ok(current);
        }
        let now = now_rfc3339();
        let event = Json::object(vec![
            ("event", Json::string("revoked")),
            ("rule_id", Json::string(id)),
            ("revoked_by", Json::string(revoked_by)),
            ("recorded_at", Json::string(&now)),
        ]);
        self.append(&event)
            .map_err(|message| RuleError::new("invalid_standing_rule", message))?;
        let mut next = current;
        next.state = RuleState::Revoked;
        next.revoked_at = Some(now.clone());
        next.updated_at = now;
        inner.rules.insert(id.to_string(), next.clone());
        Ok(next)
    }

    pub fn list(&self) -> Vec<RuleView> {
        lock(&self.inner).rules.values().cloned().collect()
    }

    pub fn get(&self, id: &str) -> Option<RuleView> {
        lock(&self.inner).rules.get(id).cloned()
    }

    pub fn matching_rule(&self, request: &PolicyRequest, now: &str) -> Option<StandingRule> {
        let inner = lock(&self.inner);
        inner
            .rules
            .values()
            .map(RuleView::to_standing)
            .find(|rule| rule.covers(request, now))
    }

    pub fn refuse(&self, spec: &RuleSpec, error: &RuleError) -> Result<(), String> {
        self.record_refusal(spec, error, &now_rfc3339())
    }

    pub fn record_use(&self, id: &str, run_id: &str, decision_id: &str) -> Result<(), String> {
        let mut inner = lock(&self.inner);
        let Some(rule) = inner.rules.get_mut(id) else {
            return Err(format!("unknown standing rule {id}"));
        };
        let now = now_rfc3339();
        let event = Json::object(vec![
            ("event", Json::string("used")),
            ("rule_id", Json::string(id)),
            ("run_id", Json::string(run_id)),
            ("decision_id", Json::string(decision_id)),
            ("recorded_at", Json::string(&now)),
        ]);
        self.append(&event)?;
        rule.uses_used += 1;
        Ok(())
    }

    fn record_refusal(&self, spec: &RuleSpec, error: &RuleError, now: &str) -> Result<(), String> {
        let event = Json::object(vec![
            ("event", Json::string("refused")),
            ("reason_code", Json::string(error.code)),
            ("message", Json::string(&error.message)),
            ("attempt", spec::spec_json(spec)),
            ("recorded_at", Json::string(now)),
        ]);
        self.append(&event)
    }

    fn append(&self, event: &Json) -> Result<(), String> {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|error| format!("open {}: {error}", self.path.display()))?;
        writeln!(file, "{event}")
            .and_then(|_| file.sync_data())
            .map_err(|error| format!("append {}: {error}", self.path.display()))
    }

    fn next_id(&self) -> String {
        let counter = {
            let mut inner = lock(&self.inner);
            let value = inner.counter;
            inner.counter += 1;
            value
        };
        format!("rule-{}-{counter}", unix_millis())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
