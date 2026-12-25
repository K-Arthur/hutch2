use std::sync::Arc;

use hutch_daemon::json::Json;
use hutch_daemon::provider::{Difficulty, ProviderKind, RunRequest};

use crate::helpers::*;
use crate::provider_support::*;
use crate::routing::{openrouter_text_model, vision_server};

#[test]
fn invalid_vision_role_configuration_fails_load() {
    let dir = TestDir::new("mm-bad-role");
    let server = vision_server();
    let provider = provider_record_with(
        "openrouter",
        ProviderKind::OpenRouter,
        server.url(),
        vec![openrouter_text_model()],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_for(&["openrouter"], default_rules()),
    );
    write_router_fields(
        &dir.app_data(),
        vec![(
            "roles",
            Json::object(vec![(
                "vision_qc",
                role_route("openrouter", "vendor/text-only"),
            )]),
        )],
    );
    let error = hutch_daemon::provider::load_config(&dir.app_data()).expect_err("bad role");
    assert!(error.contains("vision_not_supported"), "{error}");
}

#[test]
fn off_peak_hint_is_evaluated_for_background_routine_only() {
    let dir = TestDir::new("mm-offpeak-route");
    let server = vision_server();
    let provider = provider_record_with(
        "openrouter",
        ProviderKind::OpenRouter,
        server.url(),
        vec![openrouter_text_model()],
    );
    setup(
        &dir.app_data(),
        vec![provider],
        router_for(&["openrouter"], default_rules()),
    );
    let policy = hutch_daemon::json::parse(
        r#"{"enabled":true,"timezone":"UTC","windows":[{"days":["mon","tue","wed","thu","fri","sat","sun"],"start":"00:00","end":"00:00"}],"applies_to":["background_routine"],"max_defer_seconds":3600}"#,
    )
    .expect("json");
    write_router_fields(&dir.app_data(), vec![("off_peak", policy)]);
    let store = open_store(&dir.app_data());
    let credentials = Arc::new(MemoryCredentials::new().with(SECRET_REF, "mm-secret"));
    let router = make_router(&dir.app_data(), store, credentials);
    let mut background = RunRequest::new("nightly digest");
    background.difficulty = Difficulty::Trivial;
    background.task_class = Some("background_routine".to_string());
    background.prefer_off_peak = true;
    let decision = router.route(&background).expect("background route");
    assert_eq!(
        decision.off_peak,
        hutch_daemon::provider::OffPeakDecision::RunNow
    );
    let mut interactive = RunRequest::new("chat now");
    interactive.difficulty = Difficulty::Trivial;
    interactive.prefer_off_peak = false;
    let decision = router.route(&interactive).expect("interactive route");
    assert_eq!(
        decision.off_peak,
        hutch_daemon::provider::OffPeakDecision::RunNow
    );
}
