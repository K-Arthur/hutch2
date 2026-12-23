mod replay;
mod spec;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use hutch_policy::{ActionClass, PolicyRequest, RuleState, ScopeKind, StandingRule};

use crate::json::Json;
use crate::store::{EventType, RecordDraft, Source, SourceKind, Store};
use crate::time::{now_rfc3339, unix_millis};

use replay::replay;
use spec::{MAX_USES, parse_scope_kind, validate};

pub use spec::{RuleError, RulePatch, RuleSpec, RuleView, SendExceptionSpec};

pub struct RuleStore {
    store: Arc<Store>,
    inner: Mutex<Inner>,
}

pub(super) fn snapshot_rules(records: &[Json]) -> Result<BTreeMap<String, RuleView>, String> {
    let mut inner = Inner {
        rules: BTreeMap::new(),
        counter: 1,
    };
    replay(records.iter(), &mut inner)?;
    Ok(inner.rules)
}

pub(super) struct Inner {
    pub(super) rules: BTreeMap<String, RuleView>,
    pub(super) counter: u64,
}

impl RuleStore {
    pub fn open(store: Arc<Store>) -> Result<Self, String> {
        let mut inner = Inner {
            rules: BTreeMap::new(),
            counter: 1,
        };
        let records = store.records_shared().map_err(|error| error.to_string())?;
        replay(records.iter().map(|record| record.as_ref()), &mut inner)?;
        inner.counter = inner.rules.len() as u64 + 1;
        Ok(Self {
            store,
            inner: Mutex::new(inner),
        })
    }

    pub fn create(
        &self,
        spec: &RuleSpec,
        created_by: &str,
        run_id: Option<&str>,
    ) -> Result<RuleView, RuleError> {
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
        let payload = spec::created_event(&view, spec, created_by);
        let source = match run_id {
            Some(_) => Source::hutch("hutch:policy"),
            None => client_source("standing-rule-create"),
        };
        self.append(payload, run_id, &now, source)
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
        let payload = spec::edited_event(&next, patch, edited_by);
        self.append(payload, None, &now, client_source("standing-rule-edit"))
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
        let payload = spec::revoked_event(id, revoked_by);
        self.append(payload, None, &now, client_source("standing-rule-revoke"))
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
        let payload = spec::used_event(id, decision_id);
        self.append(payload, Some(run_id), &now, Source::hutch("hutch:policy"))?;
        rule.uses_used += 1;
        Ok(())
    }

    fn record_refusal(&self, spec: &RuleSpec, error: &RuleError, now: &str) -> Result<(), String> {
        let payload = spec::refused_event(spec, error);
        self.append(payload, None, now, Source::hutch("hutch:policy"))
    }

    fn append(
        &self,
        payload: Json,
        run_id: Option<&str>,
        occurred_at: &str,
        source: Source,
    ) -> Result<(), String> {
        let draft = match run_id {
            Some(run_id) => RecordDraft::new(
                EventType::StandingRule,
                run_id,
                occurred_at,
                source,
                payload,
            ),
            None => {
                RecordDraft::store_scoped(EventType::StandingRule, occurred_at, source, payload)
            }
        };
        self.store
            .append(draft)
            .map(|_| ())
            .map_err(|error| error.to_string())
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

fn client_source(reference: &str) -> Source {
    Source {
        kind: SourceKind::Client,
        reference: reference.to_string(),
        seq: None,
        direction: None,
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
