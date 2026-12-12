use super::{ChatSummary, FixtureStore};
use serde_json::{Value, json};

pub(super) fn list_activity(store: &FixtureStore) -> Value {
    let states = [
        ("needs-you", "Needs you"),
        ("running", "Running"),
        ("failed", "Failed"),
        ("finished", "Finished"),
    ];
    let mut groups = Vec::new();
    for (state, label) in states {
        let chats: Vec<ChatSummary> = store
            .sorted_public()
            .into_iter()
            .filter(|chat| chat.kind != "main" && chat.state == state)
            .map(|chat| store.summary(chat))
            .collect();
        if chats.is_empty() {
            continue;
        }
        groups.push(json!({
            "state": state,
            "label": label,
            "count": chats.len(),
            "chats": chats,
        }));
    }
    let count = |state: &str| {
        store
            .public_chats()
            .filter(|chat| chat.kind != "main" && chat.state == state)
            .count()
    };
    let mut parts = Vec::new();
    let needs = count("needs-you");
    let running = count("running");
    let failed = count("failed");
    if needs > 0 {
        parts.push(format!("{needs} need you"));
    }
    if running > 0 {
        parts.push(format!("{running} are running"));
    }
    if failed > 0 {
        parts.push(format!("{failed} failed"));
    }
    let headline = if parts.is_empty() {
        "All caught up".to_string()
    } else {
        parts.join(", ")
    };
    let seed = store.activity_seed();
    json!({
        "date_label": seed.get("date_label").cloned().unwrap_or(json!("")),
        "since": seed.get("since").cloned().unwrap_or(json!("")),
        "summary": seed.get("summary").cloned().unwrap_or(json!("")),
        "updates": seed.get("updates").cloned().unwrap_or(json!([])),
        "headline": headline,
        "groups": groups,
    })
}
