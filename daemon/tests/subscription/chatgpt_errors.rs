use hutch_daemon::subscription::callback::Phase;
use hutch_daemon::subscription::flow::SignInFlow;
use hutch_daemon::subscription::{account, store};

use crate::fake::{CLIENT, World, browser_return, settle};

fn failed_code(phase: Phase) -> String {
    match phase {
        Phase::Failed { code, .. } => code,
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[test]
fn a_callback_with_the_wrong_state_is_refused_and_the_attempt_stays_open() {
    let world = World::new("chatgpt-state");
    let flow = SignInFlow::new();
    let attempt = flow
        .start(&world.app_data(), &world.deps, false)
        .expect("start");
    let (status, _) = browser_return(
        &attempt.redirect_uri,
        &format!("code=code-1&state=forged&client_id={CLIENT}"),
    );
    assert_eq!(status, 400);
    let (status, _) = browser_return(
        &attempt.redirect_uri.replace("/auth/callback", "/other"),
        "x=1",
    );
    assert_eq!(status, 404);
    assert_eq!(flow.view().expect("view").phase, Phase::Pending);
    assert!(world.server.requests().iter().all(|r| r.path != "/token"));
    browser_return(
        &attempt.redirect_uri,
        &format!("code=code-1&state=test-state&client_id={CLIENT}"),
    );
    assert!(matches!(settle(&flow), Phase::Connected { .. }));
}

#[test]
fn a_declined_sign_in_stores_nothing() {
    let world = World::new("chatgpt-declined");
    let flow = SignInFlow::new();
    let attempt = flow
        .start(&world.app_data(), &world.deps, false)
        .expect("start");
    browser_return(
        &attempt.redirect_uri,
        "error=access_denied&state=test-state",
    );
    assert_eq!(failed_code(settle(&flow)), "sign_in_declined");
    assert!(
        store::load_tokens(world.credentials.as_ref())
            .expect("tokens")
            .is_none()
    );
}

#[test]
fn a_first_sign_in_without_an_issued_client_is_incomplete() {
    let world = World::new("chatgpt-noclient");
    let flow = SignInFlow::new();
    let attempt = flow
        .start(&world.app_data(), &world.deps, false)
        .expect("start");
    browser_return(&attempt.redirect_uri, "code=code-1&state=test-state");
    assert_eq!(failed_code(settle(&flow)), "registration_incomplete");
}

#[test]
fn an_id_token_for_another_sign_in_is_rejected_and_nothing_is_kept() {
    let world = World::new("chatgpt-nonce");
    let flow = SignInFlow::new();
    let attempt = flow
        .start(&world.app_data(), &world.deps, false)
        .expect("start");
    browser_return(
        &attempt.redirect_uri,
        &format!("code=code-wrong-nonce&state=test-state&client_id={CLIENT}"),
    );
    assert_eq!(failed_code(settle(&flow)), "id_token_invalid");
    assert!(
        store::load_tokens(world.credentials.as_ref())
            .expect("tokens")
            .is_none()
    );
}

#[test]
fn signing_back_in_to_a_different_account_is_refused() {
    let world = World::new("chatgpt-identity");
    let flow = SignInFlow::new();
    let attempt = flow
        .start(&world.app_data(), &world.deps, false)
        .expect("start");
    browser_return(
        &attempt.redirect_uri,
        &format!("code=code-1&state=test-state&client_id={CLIENT}"),
    );
    assert!(matches!(settle(&flow), Phase::Connected { .. }));
    let again = flow
        .start(&world.app_data(), &world.deps, false)
        .expect("again");
    browser_return(
        &again.redirect_uri,
        &format!("code=code-other&state=test-state&client_id={CLIENT}"),
    );
    assert_eq!(failed_code(settle(&flow)), "account_mismatch");
}

#[test]
fn a_rejected_refresh_clears_the_tokens_and_asks_for_a_new_sign_in() {
    let world = World::new("chatgpt-reused");
    let flow = SignInFlow::new();
    let attempt = flow
        .start(&world.app_data(), &world.deps, false)
        .expect("start");
    browser_return(
        &attempt.redirect_uri,
        &format!("code=code-short&state=test-state&client_id={CLIENT}"),
    );
    assert!(matches!(settle(&flow), Phase::Connected { .. }));
    let mut tokens = store::load_tokens(world.credentials.as_ref())
        .expect("t")
        .expect("s");
    tokens.refresh_token = "refresh-stale".to_string();
    store::save_tokens(world.credentials.as_ref(), &tokens).expect("save");
    let error = account::access_token(&world.app_data(), &world.deps).expect_err("rejected");
    assert_eq!((error.code, error.status), ("sign_in_required", 401));
    assert!(
        store::load_tokens(world.credentials.as_ref())
            .expect("tokens")
            .is_none()
    );
    let record = store::load_record(&world.app_data()).expect("record");
    assert_eq!(
        record.signed_out_reason.as_deref(),
        Some("refresh_rejected")
    );
    assert_eq!(record.client_id.as_deref(), Some(CLIENT));
}
