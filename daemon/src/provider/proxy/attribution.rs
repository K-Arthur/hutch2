//! Who a provider-proxy request belongs to.
//!
//! Every model call reaches the loopback proxy with a bearer token Hutch
//! minted for one principal: an agent (one token per agent, minted when the
//! engine starts and passed to ZeroClaw only through its environment) or a
//! coding run. The proxy refuses a request whose token Hutch did not mint, so
//! another local process cannot spend on a run's key or budget. A known
//! principal is matched to its live run; an agent has at most one live run.
//!
//! Only SHA-256 digests of tokens are held, so a lookup never compares the
//! secret itself and a dump of this table reveals no usable token.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::provider::routing::PinnedRoute;

const TOKEN_BYTES: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Principal {
    Agent(String),
    Run(String),
}

#[derive(Clone, Debug)]
pub struct ActiveRun {
    pub run_id: String,
    pub bot_id: String,
    pub conversation_id: String,
    pub pinned: Option<PinnedRoute>,
    pub persistent: bool,
    pub cancel: Arc<AtomicBool>,
    /// Set when this agent works as a delegate inside another agent's run:
    /// the delegating agent. Its calls bill that run and stop with it.
    pub delegated_by: Option<String>,
}

impl ActiveRun {
    fn new(run_id: &str, bot_id: &str, conversation_id: &str) -> Self {
        Self {
            run_id: run_id.to_string(),
            bot_id: bot_id.to_string(),
            conversation_id: conversation_id.to_string(),
            pinned: None,
            persistent: false,
            cancel: Arc::new(AtomicBool::new(false)),
            delegated_by: None,
        }
    }
}

/// What a presented bearer token resolves to.
#[derive(Clone, Debug)]
pub enum Lookup {
    /// No token, or one Hutch never minted or has revoked.
    Unknown,
    /// A valid token whose principal has no live run.
    Idle(Principal),
    Active(ActiveRun),
}

#[derive(Debug, Default)]
struct Inner {
    by_digest: HashMap<String, Principal>,
    digest_of: HashMap<Principal, String>,
    active: HashMap<Principal, ActiveRun>,
}

#[derive(Debug, Default)]
pub struct ProxyAttribution {
    inner: Mutex<Inner>,
}

impl ProxyAttribution {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mints a fresh token for one principal, revoking any earlier one.
    pub fn mint(&self, principal: Principal) -> Result<String, String> {
        let token = random_token()?;
        let digest = crate::sha256::sha256_hex(token.as_bytes());
        let mut inner = lock(&self.inner);
        if let Some(old) = inner.digest_of.insert(principal.clone(), digest.clone()) {
            inner.by_digest.remove(&old);
        }
        inner.by_digest.insert(digest, principal);
        Ok(token)
    }

    /// Revokes every agent token and mints one for each listed agent, as the
    /// engine starts. Coding-run tokens are left alone.
    pub fn rotate_agents(&self, agents: &[String]) -> Result<Vec<(String, String)>, String> {
        {
            let mut inner = lock(&self.inner);
            let stale: Vec<Principal> = inner
                .digest_of
                .keys()
                .filter(|principal| matches!(principal, Principal::Agent(_)))
                .cloned()
                .collect();
            for principal in stale {
                revoke_locked(&mut inner, &principal);
            }
        }
        agents
            .iter()
            .map(|agent| Ok((agent.clone(), self.mint(Principal::Agent(agent.clone()))?)))
            .collect()
    }

    /// Withdraws a principal's token at once; its next model call is refused.
    pub fn revoke(&self, principal: &Principal) {
        revoke_locked(&mut lock(&self.inner), principal);
    }

    pub fn resolve(&self, token: Option<&str>) -> Lookup {
        let Some(token) = token.filter(|token| !token.is_empty()) else {
            return Lookup::Unknown;
        };
        let digest = crate::sha256::sha256_hex(token.as_bytes());
        let inner = lock(&self.inner);
        let Some(principal) = inner.by_digest.get(&digest) else {
            return Lookup::Unknown;
        };
        match inner.active.get(principal) {
            Some(active) => Lookup::Active(active.clone()),
            None => Lookup::Idle(principal.clone()),
        }
    }

    pub fn set(&self, run_id: &str, bot_id: &str) {
        self.bind_agent(ActiveRun::new(run_id, bot_id, run_id));
    }

    pub fn set_with_mode(&self, run_id: &str, bot_id: &str, persistent: bool) {
        let mut active = ActiveRun::new(run_id, bot_id, run_id);
        active.persistent = persistent;
        self.bind_agent(active);
    }

    /// Binds the run to a stable conversation id so plan-route session
    /// headers stay the same across a conversation's turns.
    pub fn set_conversation(&self, run_id: &str, bot_id: &str, conversation_id: &str) {
        self.bind_agent(ActiveRun::new(run_id, bot_id, conversation_id));
    }

    pub fn set_private(&self, run_id: &str, bot_id: &str, pinned: PinnedRoute) {
        let mut active = ActiveRun::new(run_id, bot_id, run_id);
        active.pinned = Some(pinned);
        self.bind_agent(active);
    }

    /// A coding run is its own principal with its own token, so it never
    /// shares attribution with the same bot's general turn.
    pub fn set_coding(&self, run_id: &str, bot_id: &str, conversation_id: &str) {
        let active = ActiveRun::new(run_id, bot_id, conversation_id);
        lock(&self.inner)
            .active
            .insert(Principal::Run(run_id.to_string()), active);
    }

    /// Re-points a long-lived coding process token at the run that is
    /// currently prompting. The token belongs to the process principal; the
    /// active run id is the transcript run id used for policy and cost.
    pub fn bind_coding_principal(
        &self,
        principal_id: &str,
        run_id: &str,
        bot_id: &str,
        conversation_id: &str,
    ) {
        let active = ActiveRun::new(run_id, bot_id, conversation_id);
        lock(&self.inner)
            .active
            .insert(Principal::Run(principal_id.to_string()), active);
    }

    fn bind_agent(&self, active: ActiveRun) {
        let principal = Principal::Agent(active.bot_id.clone());
        lock(&self.inner).active.insert(principal, active);
    }

    /// Lets `target` answer model calls as a delegate inside the run that
    /// `parent` is answering: its calls bill that run, share its cancel, and
    /// carry their own conversation id for the plan route. Refused when the
    /// target is answering a different run.
    pub fn bind_delegate(&self, run_id: &str, parent: &str, target: &str) -> Result<(), String> {
        let mut inner = lock(&self.inner);
        let parent_run = inner
            .active
            .get(&Principal::Agent(parent.to_string()))
            .filter(|active| active.run_id == run_id)
            .cloned()
            .ok_or_else(|| format!("{parent} is not answering run {run_id}"))?;
        let key = Principal::Agent(target.to_string());
        if let Some(existing) = inner.active.get(&key) {
            if existing.run_id == run_id {
                return Ok(());
            }
            return Err(format!("{target} is answering another turn"));
        }
        let mut delegate = parent_run;
        delegate.conversation_id = format!("{}:delegate:{target}", delegate.conversation_id);
        delegate.bot_id = target.to_string();
        delegate.delegated_by = Some(parent.to_string());
        inner.active.insert(key, delegate);
        Ok(())
    }

    /// The live run of one agent, if any.
    pub fn busy(&self, bot_id: &str) -> Option<String> {
        lock(&self.inner)
            .active
            .get(&Principal::Agent(bot_id.to_string()))
            .map(|active| active.run_id.clone())
    }

    pub fn cancel(&self, run_id: &str) {
        for active in lock(&self.inner).active.values() {
            if active.run_id == run_id {
                active.cancel.store(true, Ordering::SeqCst);
            }
        }
    }

    /// Ends the run's attribution; a later model call with the same token is
    /// idle (503), never billed to a finished run.
    pub fn finish(&self, run_id: &str) {
        lock(&self.inner)
            .active
            .retain(|_, active| active.run_id != run_id);
    }

    /// Ends a run that is its own principal (a coding run): its attribution
    /// and its token go together.
    pub fn retire_run(&self, run_id: &str) {
        self.finish(run_id);
        self.revoke(&Principal::Run(run_id.to_string()));
    }

    /// Run ids of agent principals that still hold attribution.
    pub fn agent_runs(&self) -> Vec<String> {
        lock(&self.inner)
            .active
            .iter()
            .filter(|(principal, _)| matches!(principal, Principal::Agent(_)))
            .map(|(_, active)| active.run_id.clone())
            .collect()
    }

    /// The run's own attribution, not a delegate working inside it.
    pub fn active(&self, run_id: &str) -> Option<ActiveRun> {
        lock(&self.inner)
            .active
            .values()
            .find(|active| active.run_id == run_id && active.delegated_by.is_none())
            .cloned()
    }
}

fn revoke_locked(inner: &mut Inner, principal: &Principal) {
    if let Some(digest) = inner.digest_of.remove(principal) {
        inner.by_digest.remove(&digest);
    }
}

fn random_token() -> Result<String, String> {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes)
        .map_err(|_| "the system random source is unavailable".to_string())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[cfg(test)]
#[path = "attribution_tests.rs"]
mod tests;
