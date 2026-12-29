#[path = "support/mod.rs"]
mod harness_support;
#[path = "provider_support/mod.rs"]
mod provider_support;
#[path = "acp_proxy_support/mod.rs"]
mod proxy_support;

use hutch_daemon::json::Json;

use proxy_support::*;

#[test]
fn hutch_persona_and_memory_reach_the_proxied_model_call() {
    let server = costing_server(Some(0), "Relace");
    let provider = proxied_provider(server.url(), vec![cached_model("vendor/cheap")]);
    let router = sticky_router("openrouter", "bot-a", "vendor/cheap");
    let harness = Harness::new(
        "proxy-layers",
        provider,
        router,
        &proxy_request("vendor/cheap"),
    );
    let mut config = hutch_daemon::bots::config::load_optional(&harness.app_data, "bot-a")
        .expect("load")
        .expect("bot-a");
    config.persona = "HUTCH-PERSONA-TOKEN".to_string();
    hutch_daemon::bots::config::save(&harness.app_data, &config).expect("save");
    std::fs::create_dir_all(harness.app_data.join("memory/bots")).expect("memory dir");
    std::fs::write(
        harness.app_data.join("memory/bots/bot-a.md"),
        "HUTCH-MEMORY-TOKEN",
    )
    .expect("memory");
    let mut shared = hutch_daemon::bots::config::load_optional(&harness.app_data, "bot-b")
        .expect("load")
        .expect("bot-b");
    shared.memory.shared_with = vec!["bot-a".to_string()];
    hutch_daemon::bots::config::save(&harness.app_data, &shared).expect("save shared");
    std::fs::write(
        harness.app_data.join("memory/bots/bot-b.md"),
        "HUTCH-SHARED-TOKEN",
    )
    .expect("shared memory");
    let detail = harness.run("Reply with PONG.", "bot-a");
    assert_eq!(detail.run.state, "completed", "{:?}", detail.unmapped);
    let chat = server
        .requests()
        .into_iter()
        .find(|request| request.path.ends_with("/chat/completions"))
        .expect("chat request");
    let body = chat.json();
    let messages = body
        .get("messages")
        .and_then(Json::as_array)
        .expect("messages");
    let system = messages
        .iter()
        .filter(|message| message.get("role").and_then(Json::as_str) == Some("system"))
        .filter_map(|message| message.get("content").and_then(Json::as_str))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(system.contains("HUTCH-PERSONA-TOKEN"), "{system}");
    assert!(system.contains("HUTCH-MEMORY-TOKEN"), "{system}");
    assert!(system.contains("HUTCH-SHARED-TOKEN"), "{system}");
}
