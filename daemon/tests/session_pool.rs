//! The session pool against a fake engine that keeps sessions across child
//! restarts, replays history on `session/load` and caps open sessions at ten.

#[path = "support/mod.rs"]
mod support;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hutch_daemon::json::{self, Json};
use hutch_daemon::supervisor::{
    ConversationSession, PromptTurn, RunRecord, RunState, SessionOpening, Supervisor,
};
use support::{TestDir, config, pin_for, wait_until, write_agent, write_fake, write_policy};

const FAKE: &str = include_str!("session_pool_support/fake_sessions.py");

struct Pool {
    dir: TestDir,
    supervisor: Supervisor,
    observed: Arc<Mutex<Vec<String>>>,
}

impl Pool {
    fn new(name: &str, agents: &[&str]) -> Self {
        let dir = TestDir::new(name);
        let workspace = dir.path().join("workspace");
        write_policy(&dir.app_data(), &workspace, 60);
        for agent in agents {
            write_agent(&dir.app_data(), agent, &dir.path().join(agent));
        }
        let fake = write_fake(dir.path(), "zeroclaw", FAKE);
        let pin = pin_for(&fake, "0.9.0", name);
        let settings = config(dir.app_data(), Some(fake), pin, Duration::from_secs(3));
        let mut supervisor = Supervisor::new(settings).expect("supervisor");
        supervisor.start().expect("start");
        let observed = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&observed);
        supervisor.set_inbound_observer(Some(Arc::new(move |line: &str| {
            sink.lock().expect("observed").push(line.to_string());
        })));
        Self {
            dir,
            supervisor,
            observed,
        }
    }

    fn run(
        &mut self,
        agent: &str,
        prompt: &str,
        conversation: Option<ConversationSession>,
    ) -> RunRecord {
        let mut turn = PromptTurn::new(prompt);
        turn.bot_id = agent.to_string();
        turn.conversation = conversation;
        let run = self.supervisor.begin_run(turn).expect("begin run");
        self.supervisor.prompt(&run.run_id, prompt).expect("prompt");
        run
    }

    fn wait(&self, run_id: &str) -> RunState {
        let mut state = RunState::Running;
        let ended = wait_until(Duration::from_secs(5), || {
            state = self
                .supervisor
                .status()
                .runs
                .iter()
                .find(|run| run.run_id == run_id)
                .map(|run| run.state)
                .unwrap_or(RunState::Running);
            state.is_terminal()
        });
        assert!(ended, "run {run_id} did not end");
        state
    }

    fn calls(&self, method: &str) -> Vec<Json> {
        calls(self.dir.path(), method)
    }

    fn replies(&self) -> Vec<String> {
        self.observed
            .lock()
            .expect("observed")
            .iter()
            .filter_map(|line| json::parse(line).ok())
            .filter_map(|message| {
                let result = message.get("result")?;
                result.get("stopReason")?;
                result.get("content")?.as_str().map(str::to_string)
            })
            .collect()
    }

    fn observed_updates(&self, kind: &str) -> usize {
        let needle = format!("\"sessionUpdate\":\"{kind}\"");
        self.observed
            .lock()
            .expect("observed")
            .iter()
            .filter(|line| line.replace(' ', "").contains(&needle))
            .count()
    }
}

fn calls(dir: &Path, method: &str) -> Vec<Json> {
    std::fs::read_to_string(dir.join("calls.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| json::parse(line).ok())
        .filter(|call| call.get("method").and_then(Json::as_str) == Some(method))
        .filter_map(|call| call.get("params").cloned())
        .collect()
}

fn session_of(params: &Json) -> String {
    params
        .get("sessionId")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

fn conversation(known: Option<&str>) -> Option<ConversationSession> {
    Some(ConversationSession {
        conversation_id: "conv-1".to_string(),
        known_session: known.map(str::to_string),
    })
}

fn opening(run: &RunRecord) -> SessionOpening {
    run.opening.clone().expect("opening")
}

#[test]
fn two_agents_answer_at_the_same_time() {
    let mut pool = Pool::new("pool-concurrent", &["alpha", "beta"]);
    let held = pool.run("alpha", "HOLD", None);
    let quick = pool.run("beta", "hello", None);
    assert_eq!(pool.wait(&quick.run_id), RunState::Completed);
    assert_eq!(
        pool.supervisor.status().active_run.map(|run| run.run_id),
        Some(held.run_id.clone())
    );
    pool.supervisor.cancel_run(&held.run_id).expect("cancel");
    assert_eq!(pool.wait(&held.run_id), RunState::Cancelled);
    let closed: Vec<String> = pool.calls("session/close").iter().map(session_of).collect();
    assert!(
        closed.contains(&quick.session_id.clone().expect("session")),
        "{closed:?}"
    );
    pool.supervisor.stop().expect("stop");
}

#[test]
fn a_conversation_keeps_its_session_and_reloads_it_after_a_restart() {
    let mut pool = Pool::new("pool-reload", &["alpha"]);
    let first = pool.run("alpha", "one", conversation(None));
    pool.wait(&first.run_id);
    let session = first.session_id.clone().expect("session");
    assert_eq!(opening(&first).method, "new");
    let second = pool.run("alpha", "two", conversation(Some(&session)));
    pool.wait(&second.run_id);
    assert_eq!(second.session_id.as_deref(), Some(session.as_str()));
    assert_eq!(opening(&second).method, "reuse");
    assert!(
        pool.calls("session/close").is_empty(),
        "a conversation session stays open"
    );
    pool.supervisor.stop().expect("stop");
    pool.supervisor.start().expect("restart");
    let before = pool.observed_updates("user_message_chunk");
    let third = pool.run("alpha", "three", conversation(Some(&session)));
    pool.wait(&third.run_id);
    let reopened = opening(&third);
    assert_eq!((reopened.method, reopened.replayed), ("load", 4));
    assert_eq!(third.session_id.as_deref(), Some(session.as_str()));
    assert_eq!(
        pool.observed_updates("user_message_chunk"),
        before,
        "replay is not passed on"
    );
    assert_eq!(pool.replies(), vec!["ACK 1", "ACK 2", "ACK 3"]);
    assert_eq!(pool.calls("session/new").len(), 1);
    pool.supervisor.stop().expect("stop");
}

#[test]
fn a_session_that_cannot_reload_is_replaced_and_reported_lost() {
    let mut pool = Pool::new("pool-lost", &["alpha"]);
    let run = pool.run("alpha", "one", conversation(Some("sess-gone")));
    pool.wait(&run.run_id);
    let opened = opening(&run);
    assert_eq!(opened.method, "new");
    assert!(
        opened
            .lost
            .as_deref()
            .is_some_and(|reason| reason.contains("session/load")),
        "{opened:?}"
    );
    pool.supervisor.stop().expect("stop");
}

#[test]
fn the_pool_closes_the_least_recently_used_idle_session_to_make_room() {
    let mut pool = Pool::new("pool-cap", &["alpha", "beta"]);
    pool.supervisor.set_session_cap(1);
    let kept = pool.run("alpha", "one", conversation(None));
    pool.wait(&kept.run_id);
    let kept_session = kept.session_id.clone().expect("session");
    let next = pool.run("beta", "two", None);
    pool.wait(&next.run_id);
    let closed: Vec<String> = pool.calls("session/close").iter().map(session_of).collect();
    assert_eq!(
        closed,
        vec![kept_session, next.session_id.clone().expect("session")]
    );
    let held = pool.run("alpha", "HOLD", None);
    let refused = {
        let mut turn = PromptTurn::new("three");
        turn.bot_id = "beta".to_string();
        pool.supervisor.begin_run(turn)
    };
    let error = refused.expect_err("pool is full");
    assert!(error.to_string().contains("engine session"), "{error}");
    pool.supervisor.cancel_run(&held.run_id).expect("cancel");
    pool.wait(&held.run_id);
    pool.supervisor.stop().expect("stop");
}

#[test]
fn idle_sessions_close_after_the_idle_limit_and_archive_closes_at_once() {
    let mut pool = Pool::new("pool-archive", &["alpha"]);
    let run = pool.run("alpha", "one", conversation(None));
    pool.wait(&run.run_id);
    pool.supervisor.close_idle_sessions();
    assert!(
        pool.calls("session/close").is_empty(),
        "not idle long enough"
    );
    pool.supervisor.close_conversation_sessions("conv-1");
    let closed: Vec<String> = pool.calls("session/close").iter().map(session_of).collect();
    assert_eq!(closed, vec![run.session_id.clone().expect("session")]);
    pool.supervisor.stop().expect("stop");
}
