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

#[test]
fn a_delegate_bills_the_delegating_run_and_stops_with_it() {
    let table = ProxyAttribution::new();
    let tokens = table
        .rotate_agents(&["alpha".to_string(), "beta".to_string(), "gamma".to_string()])
        .expect("rotate");
    table.set_conversation("run-a", "alpha", "conv-a");
    table.bind_delegate("run-a", "alpha", "beta").expect("bind");
    let Lookup::Active(delegate) = table.resolve(Some(&tokens[1].1)) else {
        panic!("beta is not attributed");
    };
    assert_eq!(delegate.run_id, "run-a");
    assert_eq!(delegate.bot_id, "beta");
    assert_eq!(delegate.conversation_id, "conv-a:delegate:beta");
    assert_eq!(
        table.active("run-a").map(|active| active.bot_id),
        Some("alpha".to_string()),
        "the run's own attribution is the delegating agent's"
    );
    table.set_conversation("run-g", "gamma", "conv-g");
    assert!(
        table.bind_delegate("run-a", "alpha", "gamma").is_err(),
        "a delegate busy in another run is refused"
    );
    table.cancel("run-a");
    assert!(
        delegate.cancel.load(Ordering::SeqCst),
        "cancel reaches the delegate"
    );
    table.finish("run-a");
    assert!(matches!(table.resolve(Some(&tokens[1].1)), Lookup::Idle(_)));
}
