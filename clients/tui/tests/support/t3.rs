use super::*;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use hutch_tui::api;
use hutch_tui::app::{Focus, Overlay, Screen};
use hutch_tui::events::{InputEvent, WorkerCommand};
use hutch_tui::model::{BotMemory, BotModel, BotView, Cost, RunDetail, RunSummary};
use hutch_tui::work::time::{format_rfc3339, parse_rfc3339_secs};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn bot_view(id: &str, name: &str, face: &str, configured: bool) -> BotView {
    BotView {
        id: id.into(),
        configured,
        name: name.into(),
        face: face.into(),
        job_description: format!("{name} job"),
        tools: Some(vec!["file.read".into(), "file.write".into()]),
        workspace: Some(format!("~/workspace/{id}")),
        memory: Some(BotMemory {
            shared_with: Vec::new(),
        }),
        model: Some(BotModel {
            provider: Some("openrouter".into()),
            model: Some("deepseek-v4-flash".into()),
            zdr: false,
            persistent: false,
        }),
        schedule: None,
        triggers: None,
        ..BotView::default()
    }
}

pub fn t3_app() -> App {
    let mut app = base_app();
    app.app_data = temp_dir("t3-app");
    app.main_bot = Some(bot_view("default", "Hutch", "hutch", true));
    app.bots = vec![
        app.main_bot.clone().expect("main"),
        bot_view("research", "Scout", "beacon sprite", true),
        bot_view("ledger", "Ledger", "ghost bell", true),
    ];
    app
}

pub fn temp_dir(prefix: &str) -> PathBuf {
    let unique = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "hutch-tui-{prefix}-{}-{}-{unique}",
        std::process::id(),
        hutch_tui::work::now_secs()
    ));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).expect("temp dir");
    path
}

pub fn write_models_fixture(dir: &Path, model: &str) {
    let providers = dir.join("providers");
    fs::create_dir_all(&providers).expect("providers dir");
    fs::write(
        providers.join("openrouter.json"),
        r#"{"provider":{"id":"openrouter","display_name":"OpenRouter","kind":"openrouter"},"models":[{"id":"deepseek-v4-flash","display_name":"deepseek-v4-flash","tier":"cheap","context_length":1048576,"pricing":{"prompt_per_token":0.00000009,"completion_per_token":0.00000036}},{"id":"claude-haiku-4.5","display_name":"claude-haiku-4.5","tier":"balanced","context_length":200000,"pricing":{"prompt_per_token":0.0000008,"completion_per_token":0.000004}}]}"#,
    )
    .expect("openrouter");
    fs::write(
        providers.join("ollama.json"),
        r#"{"provider":{"id":"ollama","display_name":"Ollama","kind":"ollama"},"models":[{"id":"llama3.2:3b","display_name":"llama3.2:3b","tier":"local","context_length":128000,"pricing":{"prompt_per_token":0.0,"completion_per_token":0.0}}]}"#,
    )
    .expect("ollama");
    fs::write(
        dir.join("router.json"),
        format!(
            r#"{{"provider_order":["openrouter","ollama"],"difficulty_rules":[{{"id":"r1","difficulty":"trivial","tier":"cheap","provider":"openrouter","model":"deepseek-v4-flash","reason":"routine"}},{{"id":"r2","difficulty":"hard","tier":"frontier","provider":"openrouter","model":"claude-haiku-4.5","reason":"hard work"}}],"bots":{{"default":{{"sticky":false,"provider":"openrouter","model":"{model}","variant":null,"zdr":null}}}}}}"#
        ),
    )
    .expect("router");
}

pub fn write_memory_fixture(dir: &Path, about: &str) {
    let memory = dir.join("memory");
    fs::create_dir_all(memory.join("bots")).expect("memory dir");
    fs::write(memory.join("about-you.md"), about).expect("about");
    fs::write(
        memory.join("bots/default.md"),
        "Main assistant keeps receipts by vendor.",
    )
    .expect("bot");
}

pub fn run_started_event(
    run_seq: u64,
    store_seq: u64,
    prompt: &str,
    bot_id: &str,
    private: bool,
) -> Value {
    json!({
        "type": "run.started",
        "run_seq": run_seq,
        "store_seq": store_seq,
        "occurred_at": "2026-12-15T12:00:00.000Z",
        "source": {"kind": "hutch", "ref": "supervisor"},
        "payload": {
            "prompt": prompt,
            "bot_id": bot_id,
            "backend": "zeroclaw",
            "provider": "openrouter",
            "model": "deepseek-v4-flash",
            "private": private
        }
    })
}

pub fn run_ended_event(run_seq: u64, store_seq: u64, content: &str) -> Value {
    json!({
        "type": "run.ended",
        "run_seq": run_seq,
        "store_seq": store_seq,
        "occurred_at": "2026-12-15T12:00:05.000Z",
        "source": {"kind": "hutch", "ref": "supervisor:completed"},
        "payload": {
            "stop_reason": "end_turn",
            "content": content,
            "content_matches": true,
            "ended_at": "2026-12-15T12:00:05.000Z",
            "terminal": true
        }
    })
}

pub fn made_detail(run: RunSummary, events: Vec<Value>, unmapped: Vec<Value>) -> RunDetail {
    let mut detail = detail(run, events);
    detail.unmapped = unmapped;
    detail
}

pub fn main_run(
    id: &str,
    bot_id: &str,
    prompt: &str,
    state: &str,
    terminal: bool,
    cost: Option<f64>,
) -> RunSummary {
    let mut run = run_summary(id, state, terminal, prompt);
    run.bot_id = bot_id.into();
    run.cost = Cost {
        known: cost.is_some(),
        amount_usd: cost,
        basis: cost.map(|_| "hutch_computed".into()),
    };
    run
}

pub fn expected_presence_word(
    bot_id: &str,
    runs: &[RunSummary],
    approvals: &[hutch_tui::work::approval::ApprovalView],
) -> &'static str {
    hutch_tui::work::presence::presence_for(bot_id, runs, approvals).word()
}

pub fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

pub fn key_mod(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, modifiers)
}

pub fn wired(mut app: App) -> (App, mpsc::Receiver<WorkerCommand>) {
    let (tx, rx) = mpsc::channel();
    app.worker_tx = Some(tx);
    (app, rx)
}

pub fn press(app: &mut App, code: KeyCode) {
    app.handle_input(InputEvent::Key(key(code)));
}

pub fn press_mod(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    app.handle_input(InputEvent::Key(key_mod(code, modifiers)));
}

pub fn type_text(app: &mut App, text: &str) {
    for ch in text.chars() {
        press(app, KeyCode::Char(ch));
    }
}

pub fn drain(rx: &mpsc::Receiver<WorkerCommand>) -> Vec<WorkerCommand> {
    let mut items = Vec::new();
    while let Ok(command) = rx.try_recv() {
        items.push(command);
    }
    items
}

pub fn chat_run(
    id: &str,
    bot_id: &str,
    title: &str,
    state: &str,
    terminal: bool,
    created_at: &str,
) -> (RunSummary, RunDetail) {
    let mut run = main_run(id, bot_id, title, state, terminal, Some(0.004));
    run.created_at = created_at.into();
    let detail = made_detail(
        run.clone(),
        vec![
            run_started_event(1, 1, title, bot_id, false),
            run_ended_event(2, 2, "3 duplicates found"),
        ],
        vec![],
    );
    (run, detail)
}

pub fn keyboard_app() -> App {
    let mut app = t3_app();
    let dir = temp_dir("input-search");
    write_models_fixture(&dir, "deepseek-v4-flash");
    write_memory_fixture(&dir, "Keeps receipts by vendor.");
    app.set_app_data(dir);
    let mut scout = bot_view("research", "Scout", "beacon sprite", true);
    scout.job_description = "Research receipts and triage".into();
    app.bots[1] = scout;
    let today = api::today_utc();
    let today_ts = format!("{today}T09:15:00.000Z");
    let start = parse_rfc3339_secs(&format!("{today}T00:00:00Z")).expect("day");
    let yesterday_ts = format_rfc3339(start - 86_400 + 36_000);
    let (main_run, main_detail) = chat_run(
        "run-main",
        "default",
        "morning brief",
        "completed",
        true,
        &today_ts,
    );
    let (job_run, job_detail) = chat_run(
        "run-job",
        "research",
        "cleanup receipts",
        "completed",
        true,
        &yesterday_ts,
    );
    let channel = json!({
        "record_kind": "unmapped",
        "run_seq": 2,
        "store_seq": 2,
        "source": "hutch:channel",
        "reason": "channel message",
        "raw": {"job_chat_id": "job-receipts", "title": "receipts cleanup",
            "message": "cleanup receipts", "channel": "telegram"}
    });
    let mut job_detail = job_detail;
    job_detail.unmapped = vec![channel];
    app.runs = vec![main_run, job_run];
    app.work.details.insert("run-main".into(), main_detail);
    app.work.details.insert("run-job".into(), job_detail);
    app.active_chat_id = "main".into();
    app.screen = Screen::Chat;
    app.focus = Focus::Composer;
    app.overlay = Overlay::None;
    app
}
