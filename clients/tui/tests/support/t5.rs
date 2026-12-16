use super::t3::{bot_view, main_run, t3_app, temp_dir, write_memory_fixture};
use super::*;
use hutch_tui::events::AppEvent;
use hutch_tui::model::ProviderKeys;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

pub fn t5_app(prefix: &str) -> App {
    let mut app = t3_app();
    app.app_data = temp_dir(prefix);
    app
}

pub fn write_text(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("parent dir");
    }
    fs::write(path, text).expect("write fixture");
}

pub fn write_approvals_settings(dir: &Path, batch: bool) {
    write_text(
        &dir.join("desktop/approvals-settings.json"),
        &format!("{{\"batch_low_risk\": {batch}}}\n"),
    );
}

pub fn write_watchers_config(dir: &Path) {
    write_text(
        &dir.join("watchers/config.json"),
        &format!(
            "{}\n",
            json!({
                "schema_version": "1.0.0",
                "poll_seconds": 60,
                "wake_bar": {"min_changed_items": 2},
                "sources": [{
                    "id": "docs",
                    "kind": "folder",
                    "path": "watched",
                    "bot_id": "alpha"
                }]
            })
        ),
    );
}

pub fn write_store_records(dir: &Path, records: &[Value]) {
    let mut text = String::new();
    for record in records {
        text.push_str(&record.to_string());
        text.push('\n');
    }
    write_text(&dir.join("transcript/events.jsonl"), &text);
}

pub fn routine_bot() -> hutch_tui::model::BotView {
    let mut bot = bot_view("alpha", "Mail", "ghost bell", true);
    bot.job_description = "Morning brief".into();
    bot.schedule = Some(
        serde_json::from_value(json!({
            "kind": "cron",
            "expression": "0 7 * * *",
            "timezone": "America/Vancouver"
        }))
        .expect("schedule"),
    );
    bot.triggers = Some(vec![
        serde_json::from_value(json!({"kind": "webhook", "path": "/hooks/job"})).expect("trigger"),
    ]);
    bot
}

pub fn routine_records() -> Vec<Value> {
    let mut records = schedule_records();
    records.extend(other_records());
    records
}

fn schedule_records() -> Vec<Value> {
    vec![
        json!({
            "store_seq": 1, "record_kind": "unmapped", "source": "hutch:scheduler",
            "reason": "schedule armed",
            "raw": {"bot_id": "alpha", "fingerprint": "0 7 * * *|America/Vancouver", "expression": "0 7 * * *", "timezone": "America/Vancouver", "armed_at": "2026-12-14T14:00:00Z"}
        }),
        json!({
            "store_seq": 2, "record_kind": "unmapped", "source": "hutch:scheduler",
            "reason": "schedule fired",
            "raw": {"bot_id": "alpha", "fingerprint": "0 7 * * *|America/Vancouver", "expression": "0 7 * * *", "timezone": "America/Vancouver", "scheduled_for": "2026-12-15T14:00:00Z", "scheduled_for_local": "2026-12-15T07:00:00", "run_id": "run-sched", "skipped_occurrences": 1}
        }),
        json!({
            "store_seq": 3, "record_kind": "unmapped", "source": "hutch:scheduler",
            "reason": "schedule skipped",
            "raw": {"bot_id": "alpha", "fingerprint": "0 7 * * *|America/Vancouver", "expression": "0 7 * * *", "timezone": "America/Vancouver", "scheduled_for": "2026-12-16T14:00:00Z", "scheduled_for_local": "2026-12-16T07:00:00", "reason": "bot_busy", "existing_run_id": "run-busy", "existing_run_state": "waiting_approval", "skipped_occurrences": 0}
        }),
        json!({
            "store_seq": 4, "record_kind": "unmapped", "source": "hutch:scheduler",
            "reason": "trigger fired",
            "raw": {"bot_id": "alpha", "trigger_key": "alpha:0", "trigger_kind": "webhook", "run_id": "run-trig", "fired_at": "2026-12-16T12:00:00Z"}
        }),
    ]
}

fn other_records() -> Vec<Value> {
    vec![
        json!({
            "store_seq": 10, "type": "approval.requested", "run_id": "run-wait",
            "source": {"kind": "hutch", "ref": "policy"},
            "payload": {"approval_id": "a-1", "summary": "path: notes.txt"}
        }),
        json!({
            "store_seq": 11, "record_kind": "unmapped", "source": "hutch:watcher",
            "reason": "watch diff",
            "raw": {"source_id": "watched-docs", "diff_id": "diff-1", "changes": [{"change": "added", "item_id": "fresh.txt"}]}
        }),
    ]
}

pub fn digest_value() -> Value {
    json!({
        "digest_id": "digest:2026-12-16T14:00:00Z",
        "scheduled_for": "2026-12-16T14:00:00Z",
        "scheduled_for_local": "2026-12-16T07:00:00",
        "timezone": "America/Vancouver",
        "generated_at": "2026-12-16T14:00:05Z",
        "skipped_occurrences": 1,
        "runs": [{"run_id": "run-sched"}],
        "parked": [{"approval_id": "a-1"}],
        "failed_or_interrupted": [],
        "spend": {"known": false, "amount_usd": null, "unknown_runs": ["run-sched"]}
    })
}

pub fn feed_app() -> App {
    let mut app = t5_app("feed");
    let dir = app.app_data.clone();
    write_watchers_config(&dir);
    write_store_records(&dir, &routine_records());
    write_memory_fixture(&dir, "Keeps receipts by vendor.");
    let waiting = main_run(
        "run-wait",
        "alpha",
        "waiting work",
        "waiting_approval",
        false,
        Some(0.02),
    );
    let mut private = main_run(
        "run-private",
        "default",
        "private salary negotiation",
        "completed",
        true,
        Some(0.001),
    );
    private.private = true;
    let failed = main_run("run-sched", "alpha", "scheduled job", "failed", true, None);
    app.runs = vec![waiting, private, failed];
    app.work.approvals = vec![approval(
        "a-1",
        "run-wait",
        "write",
        "write_file",
        "notes.txt",
        &["approve_once", "deny"],
        "2099-12-31T00:00:00.000Z",
        "pd-wait",
    )];
    app.work.approvals_loaded = true;
    app.bots.push(routine_bot());
    app
}

pub fn load_brief(app: &mut App, value: Value) {
    app.open_feed();
    app.update(AppEvent::Brief(Ok(value)));
}

pub fn write_provider_fixture(dir: &Path) {
    write_text(
        &dir.join("providers/openrouter.json"),
        &format!(
            "{}\n",
            json!({
                "provider": {
                    "id": "openrouter",
                    "kind": "openrouter",
                    "display_name": "OpenRouter",
                    "api_base": "https://openrouter.ai/api/v1",
                    "auth": {"method": "api_key", "credential_ref": "keychain:hutch/openrouter/default"}
                },
                "fetched_at": "2026-12-15T00:00:00Z",
                "models": [
                    {"id": "deepseek-v4-flash", "display_name": "deepseek-v4-flash", "tier": "cheap", "context_length": 1048576, "pricing": {"prompt_per_token": 0.00000009, "completion_per_token": 0.00000036}},
                    {"id": "claude-haiku-4.5", "display_name": "claude-haiku-4.5", "tier": "balanced", "context_length": 200000, "pricing": {"prompt_per_token": 0.0000008, "completion_per_token": 0.000004}}
                ],
                "zdr": {"enabled": true, "enforcement": "per_request", "scope": "inference_routing_only"},
                "bot_keys": [{
                    "bot_id": "default",
                    "key_ref": "keychain:hutch/openrouter/default",
                    "provider_spend_limit_usd": 2.0,
                    "limit_enforced_by": "provider",
                    "hutch_cap_usd": 0.5
                }]
            })
        ),
    );
    write_text(
        &dir.join("providers/ollama.json"),
        &format!(
            "{}\n",
            json!({
                "provider": {"id": "ollama", "kind": "ollama", "display_name": "Ollama", "api_base": "http://127.0.0.1:11434", "auth": {"method": "none"}},
                "models": [{"id": "llama3.2:3b", "display_name": "llama3.2:3b", "tier": "local", "context_length": 128000}]
            })
        ),
    );
    write_text(
        &dir.join("router.json"),
        &format!(
            "{}\n",
            json!({
                "provider_order": ["openrouter", "ollama"],
                "difficulty_rules": [
                    {"id": "r1", "difficulty": "trivial", "tier": "cheap", "provider": "openrouter", "model": "deepseek-v4-flash", "reason": "routine"},
                    {"id": "r2", "difficulty": "hard", "tier": "frontier", "provider": "openrouter", "model": "claude-haiku-4.5", "reason": "hard work"}
                ],
                "bots": {"default": {"sticky": true, "provider": "openrouter", "model": "deepseek-v4-flash", "zdr": true}}
            })
        ),
    );
}

pub fn provider_keys_fixture() -> ProviderKeys {
    serde_json::from_value(json!({
        "active": true,
        "records": [{
            "provider": "openrouter",
            "bot_id": "default",
            "key_ref": "keychain:hutch/openrouter/default",
            "provider_spend_limit_usd": 2.0,
            "limit_enforced_by": "provider",
            "hutch_cap_usd": 0.5
        }],
        "zdr": [{
            "provider": "openrouter",
            "enabled": true,
            "enforcement": "per_request",
            "scope": "inference_routing_only",
            "excludes": ["plugins"],
            "note": "inference routing only"
        }]
    }))
    .expect("provider keys")
}

pub fn write_drafts_fixture(dir: &Path) {
    write_text(
        &dir.join("drafts/draft-run-1.meta.json"),
        &format!(
            "{}\n",
            json!({
                "id": "draft-run-1",
                "name": "Overnight review.md",
                "kind": "Draft",
                "size": "93 B",
                "status": "needs-you",
                "made_by": "alpha",
                "made_by_name": "Mail",
                "from_chat_id": "task-schedule-alpha",
                "from_chat_title": "Overnight review",
                "when": "2026-12-15T22:35:05Z",
                "filter": "drafts",
                "summary": "Scheduled report",
                "body": ["Scheduled report", "Checked the overnight inbox."],
                "sources": "Sources: 2 records from this run.",
                "source_items": [
                    {"kind": "tool", "label": "write_file", "detail": "notes.txt", "seq": 12, "href": "#/runs/run-1"},
                    {"kind": "tool", "label": "shell", "detail": "echo hello", "seq": 16, "href": "#/runs/run-1"}
                ],
                "versions": [{"label": "Version 1 - 2026-12-15T22:35:05Z", "note": "Produced by this run", "current": true}],
                "exports": [{"label": "Markdown", "note": "The same file, as it is"}],
                "prompt": "Review the overnight inbox",
                "run_id": "run-1",
                "chat_id": "task-schedule-alpha"
            })
        ),
    );
    write_text(
        &dir.join("drafts/draft-run-1.md"),
        "Scheduled report\n\nChecked the overnight inbox, wrote notes.txt and confirmed the command ran.\n",
    );
}

pub fn compact_and_wide(app: &App) -> (String, String) {
    (
        text(&hutch_tui::ui::render(app, 120, 40)),
        text(&hutch_tui::ui::render(app, 80, 24)),
    )
}

pub fn assert_frame_size(app: &App, width: usize, height: usize) -> String {
    let buffer = hutch_tui::ui::render(app, width, height);
    let lines = buffer.lines();
    assert_eq!(lines.len(), height);
    for line in &lines {
        assert_eq!(line.chars().count(), width);
    }
    lines.join("\n")
}
