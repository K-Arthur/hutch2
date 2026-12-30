use hutch_daemon::json::Json;
use hutch_daemon::provider::auth::{AccountProfile, AuthKind, upsert_profile};

use crate::harness::{Harness, TOKEN};

#[test]
fn provider_catalog_routes_require_auth_and_report_honest_counts() {
    let harness = Harness::new("providers-catalog");
    let (status, _) = harness.call("GET", "/v1/providers", None, "");
    assert_eq!(status, 401);

    let view = harness.get("/v1/providers");
    let counts = view.get("counts").expect("counts");
    assert_eq!(counts.get("hosted").and_then(Json::as_u64), Some(50));
    assert_eq!(counts.get("local").and_then(Json::as_u64), Some(6));
    assert_eq!(counts.get("subscriptions").and_then(Json::as_u64), Some(4));
    let providers = view
        .get("providers")
        .and_then(Json::as_array)
        .expect("providers");
    assert_eq!(providers.len(), 60);
    let text = view.to_string();
    assert!(!text.contains("sk-"));
    let openai = providers
        .iter()
        .find(|item| item.get("id").and_then(Json::as_str) == Some("openai"))
        .expect("openai");
    assert_eq!(
        openai.get("protocol").and_then(Json::as_str),
        Some("openai_chat_completions")
    );
    assert_eq!(
        openai.get("status").and_then(Json::as_str),
        Some("not_connected")
    );
}

#[test]
fn provider_catalog_filters_and_detail_are_honest() {
    let harness = Harness::new("providers-catalog-detail");
    let local = harness.get("/v1/providers?category=local");
    assert_eq!(
        local
            .get("providers")
            .and_then(Json::as_array)
            .map(<[Json]>::len),
        Some(6)
    );
    let gateways = harness.get("/v1/providers?group=gateway");
    assert!(
        gateways
            .get("providers")
            .and_then(Json::as_array)
            .is_some_and(|items| !items.is_empty())
    );
    let filtered = harness.get("/v1/providers?capability=image_input");
    assert!(
        filtered
            .get("providers")
            .and_then(Json::as_array)
            .is_some_and(|items| items.is_empty())
    );
    let (status, _) = harness.call(
        "GET",
        "/v1/providers?capability=teleportation",
        Some(TOKEN),
        "",
    );
    assert_eq!(status, 400);
    let (status, _) = harness.call("POST", "/v1/providers", Some(TOKEN), "{}");
    assert_eq!(status, 405);
    let detail = harness.get("/v1/providers/openai");
    assert_eq!(detail.get("id").and_then(Json::as_str), Some("openai"));
    assert_eq!(detail.get("models"), Some(&Json::Array(Vec::new())));
    let (status, _) = harness.call("GET", "/v1/providers/mystery", Some(TOKEN), "");
    assert_eq!(status, 404);
    let (status, _) = harness.call("GET", "/v1/providers/openai/models", Some(TOKEN), "");
    assert_eq!(status, 200);
}

#[test]
fn runtime_selection_is_independent_and_rejects_unavailable_runtimes() {
    let harness = Harness::new("providers-runtimes");
    let view = harness.get("/v1/runtimes");
    let runtimes = view
        .get("runtimes")
        .and_then(Json::as_array)
        .expect("runtimes");
    assert_eq!(runtimes.len(), 9);
    assert_eq!(
        view.get("selection")
            .and_then(|value| value.get("default"))
            .and_then(Json::as_str),
        Some("hutch_direct")
    );
    let (status, _) = harness.post(
        "/v1/runtimes/selection",
        Json::object(vec![("runtime", Json::string("native_cli"))]),
    );
    assert_eq!(status, 400);
    let (status, _) = harness.post(
        "/v1/runtimes/selection",
        Json::object(vec![("runtime", Json::string("teleport"))]),
    );
    assert_eq!(status, 400);
    let (status, selected) = harness.post(
        "/v1/runtimes/selection",
        Json::object(vec![
            ("runtime", Json::string("local_openai_compatible")),
            ("bot_id", Json::string("default")),
        ]),
    );
    assert_eq!(status, 200, "{selected}");
    assert_eq!(
        selected
            .get("bots")
            .and_then(|value| value.get("default"))
            .and_then(Json::as_str),
        Some("local_openai_compatible")
    );
    assert!(!harness.app_data().join("router.json").exists());
    let (status, _) = harness.call("DELETE", "/v1/runtimes", Some(TOKEN), "");
    assert_eq!(status, 405);
}

#[test]
fn provider_account_routes_list_and_select_metadata_only() {
    let harness = Harness::new("providers-accounts");
    seed_accounts(&harness);
    let accounts = harness.get("/v1/providers/openai/accounts");
    let list = accounts
        .get("accounts")
        .and_then(Json::as_array)
        .expect("accounts");
    assert_eq!(list.len(), 2);
    assert!(!accounts.to_string().contains("OPENAI_WORK_KEY_VALUE"));
    assert_eq!(selected_account_id(&accounts), Some("work"));
    let (status, selected) = harness.post(
        "/v1/providers/openai/accounts/select",
        Json::object(vec![("account_id", Json::string("personal"))]),
    );
    assert_eq!(status, 200, "{selected}");
    assert_eq!(selected_account_id(&selected), Some("personal"));
}

#[test]
fn provider_account_routes_remove_and_report_missing_accounts() {
    let harness = Harness::new("providers-accounts-remove");
    seed_accounts(&harness);
    let (status, _) = harness.call(
        "DELETE",
        "/v1/providers/openai/accounts/work",
        Some(TOKEN),
        "",
    );
    assert_eq!(status, 200);
    let (status, _) = harness.call(
        "DELETE",
        "/v1/providers/openai/accounts/missing",
        Some(TOKEN),
        "",
    );
    assert_eq!(status, 404);
    let after = harness.get("/v1/providers/openai/accounts");
    assert_eq!(
        after
            .get("accounts")
            .and_then(Json::as_array)
            .map(<[Json]>::len),
        Some(1)
    );
    let (status, _) = harness.call("GET", "/v1/providers/mystery/accounts", Some(TOKEN), "");
    assert_eq!(status, 404);
}

fn seed_accounts(harness: &Harness) {
    for (id, reference) in [
        ("work", "env:OPENAI_WORK_KEY"),
        ("personal", "env:OPENAI_PERSONAL_KEY"),
    ] {
        upsert_profile(
            harness.app_data(),
            AccountProfile {
                id: id.to_string(),
                provider_id: "openai".to_string(),
                label: id.to_string(),
                auth_kind: AuthKind::Environment,
                credential_ref: reference.to_string(),
                account_identifier: Some("person@example.test".to_string()),
                scopes: vec!["chat".to_string()],
                expires_at: None,
                created_at: 0,
                updated_at: 0,
                selected: id == "work",
            },
        )
        .expect("profile");
    }
}

fn selected_account_id(view: &Json) -> Option<&str> {
    view.get("accounts")
        .and_then(Json::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("selected").and_then(Json::as_bool) == Some(true))
        })
        .and_then(|item| item.get("id").and_then(Json::as_str))
}
