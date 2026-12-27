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

    fn bind_agent(&self, active: ActiveRun) {
        let principal = Principal::Agent(active.bot_id.clone());
        lock(&self.inner).active.insert(principal, active);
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

    pub fn active(&self, run_id: &str) -> Option<ActiveRun> {
        lock(&self.inner)
            .active
            .values()
            .find(|active| active.run_id == run_id)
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
mod tests {
    use super::*;

    fn agent(id: &str) -> Principal {
        Principal::Agent(id.to_string())
    }

    #[test]
    fn unknown_and_missing_tokens_resolve_to_unknown() {
        let table = ProxyAttribution::new();
        table.mint(agent("default")).expect("mint");
        assert!(matches!(table.resolve(None), Lookup::Unknown));
        assert!(matches!(table.resolve(Some("")), Lookup::Unknown));
        assert!(matches!(table.resolve(Some("not-minted")), Lookup::Unknown));
    }

    #[test]
    fn each_agent_token_finds_only_its_own_run() {
        let table = ProxyAttribution::new();
        let tokens = table
            .rotate_agents(&["alpha".to_string(), "beta".to_string()])
            .expect("rotate");
        table.set("run-a", "alpha");
        table.set("run-b", "beta");
        for (agent_id, token) in &tokens {
            let Lookup::Active(active) = table.resolve(Some(token)) else {
                panic!("token for {agent_id} did not resolve to a run");
            };
            assert_eq!(&active.bot_id, agent_id);
        }
        table.finish("run-a");
        assert!(matches!(table.resolve(Some(&tokens[0].1)), Lookup::Idle(_)));
        assert!(matches!(
            table.resolve(Some(&tokens[1].1)),
            Lookup::Active(_)
        ));
    }

    #[test]
    fn every_turn_of_a_conversation_carries_its_conversation_id() {
        let table = ProxyAttribution::new();
        let tokens = table.rotate_agents(&["alpha".to_string()]).expect("rotate");
        let token = &tokens[0].1;
        let mut seen = Vec::new();
        for (run, conversation) in [
            ("run-1", "conv-a"),
            ("run-2", "conv-a"),
            ("run-3", "conv-b"),
        ] {
            table.set_conversation(run, "alpha", conversation);
            let Lookup::Active(active) = table.resolve(Some(token)) else {
                panic!("the turn's run is not active");
            };
            seen.push((active.run_id.clone(), active.conversation_id.clone()));
            table.finish(run);
        }
        assert_eq!(
            seen[0].1, seen[1].1,
            "two turns of one conversation share its id"
        );
        assert_ne!(seen[1].1, seen[2].1, "another conversation has another id");
        assert_eq!(seen[2].1, "conv-b");
    }

    #[test]
    fn rotation_and_revocation_refuse_old_tokens() {
        let table = ProxyAttribution::new();
        let first = table.rotate_agents(&["alpha".to_string()]).expect("first");
        let second = table.rotate_agents(&["alpha".to_string()]).expect("second");
        assert_ne!(first[0].1, second[0].1);
        assert!(matches!(table.resolve(Some(&first[0].1)), Lookup::Unknown));
        table.revoke(&agent("alpha"));
        assert!(matches!(table.resolve(Some(&second[0].1)), Lookup::Unknown));
    }

    #[test]
    fn rotation_keeps_coding_tokens_and_coding_runs_stay_separate() {
        let table = ProxyAttribution::new();
        let coding = table
            .mint(Principal::Run("run-code".to_string()))
            .expect("mint");
        table.set_coding("run-code", "default", "chat-1");
        table.set("run-chat", "default");
        table
            .rotate_agents(&["default".to_string()])
            .expect("rotate");
        let Lookup::Active(active) = table.resolve(Some(&coding)) else {
            panic!("coding token lost by agent rotation");
        };
        assert_eq!(active.run_id, "run-code");
        assert_eq!(table.busy("default").as_deref(), Some("run-chat"));
        assert_eq!(table.agent_runs(), vec!["run-chat".to_string()]);
    }

    #[test]
    fn cancel_marks_only_the_named_run() {
        let table = ProxyAttribution::new();
        table.set("run-a", "alpha");
        table.set("run-b", "beta");
        table.cancel("run-a");
        let a = table.active("run-a").expect("run-a");
        let b = table.active("run-b").expect("run-b");
        assert!(a.cancel.load(Ordering::SeqCst));
        assert!(!b.cancel.load(Ordering::SeqCst));
    }
}
