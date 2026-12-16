use hutch_daemon::json::Json;

use crate::harness::Harness;
use crate::support::FAKE_ACP;

#[test]
fn the_cloud_warning_names_the_provider_and_local_is_fully_private() {
    let harness = Harness::new("private-warning", FAKE_ACP);
    let cloud = harness.get_ok("/v1/private/model?provider=openrouter&model=cloud-model");
    assert_eq!(cloud.get("local").and_then(Json::as_bool), Some(false));
    assert_eq!(
        cloud.get("fully_private").and_then(Json::as_bool),
        Some(false)
    );
    assert_eq!(
        cloud.get("provider").and_then(Json::as_str),
        Some("openrouter")
    );
    assert_eq!(
        cloud.get("provider_name").and_then(Json::as_str),
        Some("openrouter")
    );
    let warning = cloud
        .get("warning")
        .and_then(Json::as_str)
        .expect("cloud warning");
    assert!(warning.contains("openrouter"), "{warning}");

    let local = harness.get_ok("/v1/private/model?provider=ollama&model=local-model");
    assert_eq!(local.get("local").and_then(Json::as_bool), Some(true));
    assert_eq!(
        local.get("fully_private").and_then(Json::as_bool),
        Some(true)
    );
    assert!(matches!(local.get("warning"), Some(Json::Null)));
    assert!(
        local
            .get("local_option")
            .and_then(Json::as_str)
            .is_some_and(|text| text.contains("only fully private option"))
    );

    let (status, problem) = harness.get("/v1/private/model");
    assert_eq!(status, 400, "{problem}");
    assert_eq!(
        problem.get("code").and_then(Json::as_str),
        Some("private_model_required")
    );
}
