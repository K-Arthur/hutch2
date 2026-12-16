use hutch_daemon::subscription::callback::Phase;
use hutch_daemon::subscription::encoding::parse_query;
use hutch_daemon::subscription::flow::{AttemptView, SignInFlow};
use hutch_daemon::subscription::{account, responses, store};

use crate::fake::{CLIENT, World, browser_return, field, form, id_token, settle};

fn query_of(url: &str) -> Vec<(String, String)> {
    parse_query(url.split_once('?').expect("query").1).expect("authorize query")
}

#[test]
fn first_sign_in_registers_stores_tokens_in_the_keychain_and_reuses_the_client() {
    let world = World::new("chatgpt-flow");
    let flow = SignInFlow::new();
    let attempt = flow
        .start(&world.app_data(), &world.deps, false)
        .expect("start");
    assert_eq!(attempt.phase, Phase::Pending);
    assert_registering(&attempt);

    let (status, page) = browser_return(
        &attempt.redirect_uri,
        &format!("code=code-1&state=test-state&client_id={CLIENT}&scope=openid"),
    );
    assert_eq!(status, 200, "{page}");
    let phase = settle(&flow);
    assert!(
        matches!(
            phase,
            Phase::Connected {
                plan_usage: true,
                ..
            }
        ),
        "{phase:?}"
    );
    assert_exchange(&world, &attempt);
    assert_tokens_stay_in_the_keychain(&world);

    let again = flow
        .start(&world.app_data(), &world.deps, false)
        .expect("second start");
    let query = query_of(&again.authorize_url);
    assert_eq!(field(&query, "client_id"), Some(CLIENT));
    assert_eq!(field(&query, "agent_name_hint"), None);
    assert!(field(&query, "id_token_hint").is_some());
    assert!(flow.cancel());
    assert_eq!(flow.view().expect("view").phase, Phase::Cancelled);
}

fn assert_registering(attempt: &AttemptView) {
    let query = query_of(&attempt.authorize_url);
    assert!(
        attempt
            .authorize_url
            .starts_with("https://auth.openai.com/api/accounts/authorize?")
    );
    assert_eq!(field(&query, "client_id"), Some("dynamic_agent_client"));
    assert_eq!(field(&query, "agent_name_hint"), Some("Hutch"));
    let host = field(&query, "ext_agent_host_id").expect("host");
    assert!(host.starts_with("urn:uuid:"));
    assert_eq!(field(&query, "code_challenge_method"), Some("S256"));
    assert_eq!(field(&query, "resource"), Some("https://api.openai.com/v1"));
    assert_eq!(
        field(&query, "redirect_uri"),
        Some(attempt.redirect_uri.as_str())
    );
    assert!(attempt.redirect_uri.starts_with("http://127.0.0.1:"));
    assert!(attempt.redirect_uri.ends_with("/auth/callback"));
}

fn assert_exchange(world: &World, attempt: &AttemptView) {
    let exchange = world
        .server
        .requests()
        .into_iter()
        .find(|request| request.path == "/token")
        .expect("token request");
    let pairs = form(&exchange);
    assert_eq!(field(&pairs, "client_id"), Some(CLIENT));
    assert_eq!(field(&pairs, "code_verifier"), Some("test-verifier"));
    assert_eq!(
        field(&pairs, "redirect_uri"),
        Some(attempt.redirect_uri.as_str())
    );
}

fn assert_tokens_stay_in_the_keychain(world: &World) {
    let tokens = store::load_tokens(world.credentials.as_ref())
        .expect("tokens")
        .expect("stored");
    assert_eq!(tokens.refresh_token, "refresh-1");
    let record = world.record();
    assert!(record.contains(CLIENT));
    for secret in ["access-1", "refresh-1", id_token("valid").as_str()] {
        assert!(!record.contains(secret), "record leaks a token");
    }
    let status = account::status(&world.app_data(), &world.deps).expect("status");
    assert!(status.signed_in && status.plan_usage());
}

#[test]
fn refresh_rotates_tokens_and_sign_out_revokes_but_keeps_the_client() {
    let world = World::new("chatgpt-refresh");
    let flow = SignInFlow::new();
    let attempt = flow
        .start(&world.app_data(), &world.deps, false)
        .expect("start");
    browser_return(
        &attempt.redirect_uri,
        &format!("code=code-short&state=test-state&client_id={CLIENT}"),
    );
    assert!(matches!(settle(&flow), Phase::Connected { .. }));

    let token = account::access_token(&world.app_data(), &world.deps).expect("token");
    assert_eq!(
        token, "access-2",
        "a token inside the margin is refreshed first"
    );
    let refresh = world
        .server
        .requests()
        .into_iter()
        .find(|request| {
            request.path == "/token" && request.body.contains("refresh_token=refresh-1")
        })
        .expect("refresh request");
    let pairs = form(&refresh);
    assert_eq!(field(&pairs, "grant_type"), Some("refresh_token"));
    assert_eq!(field(&pairs, "scope"), None);
    let tokens = store::load_tokens(world.credentials.as_ref())
        .expect("tokens")
        .expect("stored");
    assert_eq!(tokens.refresh_token, "refresh-2");
    assert_eq!(
        account::access_token(&world.app_data(), &world.deps).expect("cached"),
        "access-2"
    );
    assert_plan_calls(&world, &token);
    assert_revoked_and_client_kept(&world);
}

fn assert_plan_calls(world: &World, token: &str) {
    let models = responses::models(&world.deps, token).expect("models");
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].slug, "gpt-test");
    let reply = responses::test(&world.deps, token, "gpt-test").expect("test");
    assert_eq!(reply, "ready");
    let call = world
        .server
        .requests()
        .into_iter()
        .find(|request| request.path == "/v1/responses")
        .expect("responses call");
    assert_eq!(call.header("Authorization"), Some("Bearer access-2"));
    let body = call.json();
    assert_eq!(body.get("store").and_then(|v| v.as_bool()), Some(false));
    assert_eq!(body.get("stream").and_then(|v| v.as_bool()), Some(true));
}

fn assert_revoked_and_client_kept(world: &World) {
    let outcome = account::sign_out(&world.app_data(), &world.deps).expect("sign out");
    assert!(outcome.was_signed_in && outcome.revoked);
    let revoke = world
        .server
        .requests()
        .into_iter()
        .find(|request| request.path == "/revoke")
        .expect("revoke");
    let pairs = form(&revoke);
    assert_eq!(field(&pairs, "token"), Some("refresh-2"));
    assert_eq!(field(&pairs, "token_type_hint"), Some("refresh_token"));
    assert_eq!(field(&pairs, "client_id"), Some(CLIENT));
    let tokens = store::load_tokens(world.credentials.as_ref()).expect("tokens");
    assert!(tokens.is_none());
    let record = store::load_record(&world.app_data()).expect("record");
    assert_eq!(record.client_id.as_deref(), Some(CLIENT));
    assert!(record.host_id.is_some());
    assert_eq!(record.signed_out_reason.as_deref(), Some("signed_out"));
}
