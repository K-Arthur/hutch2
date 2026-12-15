use crate::AppState;
use crate::attachments;
use crate::channel::DaemonClient;
use crate::channel_jobs;
use crate::deliverables;
use crate::files_view;
use crate::fixtures::{
    AssistantSummary, AssistantView, ChatSummary, ChatView, FixtureStore, MemoryItem, SendResult,
};
use crate::platform;
use crate::search as search_engine;
use crate::selftest;
use crate::tasks;
use serde_json::{Value, json};
use std::sync::{MutexGuard, PoisonError};
use tauri::{AppHandle, State};

fn store(state: &AppState) -> Result<MutexGuard<'_, FixtureStore>, String> {
    state
        .store
        .lock()
        .map_err(|error: PoisonError<_>| format!("The fixture store is unavailable: {error}"))
}

fn daemon_client(state: &AppState) -> Option<DaemonClient> {
    state.channel.lock().ok().and_then(|slot| slot.clone())
}

#[tauri::command]
pub fn daemon_status(state: State<'_, AppState>) -> Value {
    crate::commands_run::daemon_view(&state)
}

#[tauri::command]
pub fn get_app_info(state: State<'_, AppState>) -> Result<Value, String> {
    let store = store(&state)?;
    Ok(json!({
        "name": "Hutch",
        "version": env!("CARGO_PKG_VERSION"),
        "app_data": state.app_data.to_string_lossy(),
        "preview_data": true,
        "fixtures": "clients/desktop/src-tauri/fixtures/seed.json",
        "initial_route": std::env::var("HUTCH_INITIAL_ROUTE").ok(),
        "selftest_active": state.selftest.is_some(),
        "onboarding": crate::setup::status(&state.app_data),
        "user": store.user(),
        "spend": store.spend(),
    }))
}

#[tauri::command]
pub fn list_chats(state: State<'_, AppState>) -> Result<Vec<ChatSummary>, String> {
    let (fixture, assistants) = {
        let store = store(&state)?;
        (store.list_chats(), store.assistant_slice().to_vec())
    };
    let client = daemon_client(&state);
    let jobs = tasks::summaries(client.as_ref(), &assistants);
    Ok(tasks::merge(fixture, jobs))
}

#[tauri::command]
pub fn get_chat(chat_id: String, state: State<'_, AppState>) -> Result<ChatView, String> {
    let fixture_view = { store(&state)?.get_chat(&chat_id) };
    if let Some(mut view) = fixture_view {
        if view.summary.kind == "main" {
            let assistants = { store(&state)?.assistant_slice().to_vec() };
            let client = daemon_client(&state);
            let jobs = tasks::summaries(client.as_ref(), &assistants);
            channel_jobs::attach_main_links(&mut view, &jobs);
        }
        return Ok(view);
    }
    let client = daemon_client(&state);
    let assistants = { store(&state)?.assistant_slice().to_vec() };
    tasks::view(client.as_ref(), &chat_id, &assistants, &state.app_data)
        .ok_or_else(|| "That chat is not available.".to_string())
}

#[tauri::command]
pub fn send_message(
    chat_id: String,
    text: String,
    state: State<'_, AppState>,
) -> Result<SendResult, String> {
    store(&state)?.send_message(&chat_id, &text)
}

#[tauri::command]
pub fn create_chat(
    assistant_id: String,
    state: State<'_, AppState>,
) -> Result<ChatSummary, String> {
    store(&state)?.create_chat(&assistant_id)
}

#[tauri::command]
pub fn list_assistants(state: State<'_, AppState>) -> Result<Vec<AssistantSummary>, String> {
    Ok(store(&state)?.list_assistants())
}

#[tauri::command]
pub fn get_assistant(
    assistant_id: String,
    state: State<'_, AppState>,
) -> Result<AssistantView, String> {
    store(&state)?
        .get_assistant(&assistant_id)
        .ok_or_else(|| "That assistant is not available.".to_string())
}

#[tauri::command]
pub fn list_activity(state: State<'_, AppState>) -> Result<Value, String> {
    let (mut activity, assistants) = {
        let store = store(&state)?;
        (store.list_activity(), store.assistant_slice().to_vec())
    };
    let client = daemon_client(&state);
    let jobs = tasks::summaries(client.as_ref(), &assistants);
    channel_jobs::merge_activity(&mut activity, &jobs);
    Ok(activity)
}

#[tauri::command]
pub fn list_feed(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(store(&state)?.feed())
}

#[tauri::command]
pub fn list_files(
    filter: String,
    query: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let store = store(&state)?;
    let client = daemon_client(&state);
    let files = files_view::list(&store, client.as_ref(), &state.app_data, &filter, &query)?;
    Ok(json!(files))
}

#[tauri::command]
pub fn get_file(file_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let store = store(&state)?;
    let client = daemon_client(&state);
    files_view::get(&store, client.as_ref(), &state.app_data, &file_id)?
        .map(|view| json!(view))
        .ok_or_else(|| "That file is not available.".to_string())
}

#[tauri::command]
pub fn export_file(
    file_id: String,
    destination: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let store = store(&state)?;
    let client = daemon_client(&state);
    files_view::export(
        &store,
        client.as_ref(),
        &state.app_data,
        &file_id,
        destination.as_deref(),
    )
}

#[tauri::command]
pub fn choose_attachment(state: State<'_, AppState>) -> Result<Value, String> {
    let path = attachments::choose(&state.app_data)?;
    Ok(json!({ "path": path }))
}

#[tauri::command]
pub fn check_attachment(path: String, state: State<'_, AppState>) -> Result<Value, String> {
    attachments::check(&state.app_data, &path)
}

#[tauri::command]
pub fn allow_attachment(
    path: String,
    chat_id: String,
    chat_title: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let file = attachments::allow(&state.app_data, &path, &chat_id, &chat_title)?;
    Ok(json!(files_view::view_of(file)))
}

#[tauri::command]
pub fn open_hutch_folder(
    file_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let folder = file_id
        .as_deref()
        .and_then(|id| attachments::path_for(&state.app_data, id))
        .and_then(|path| {
            std::path::PathBuf::from(path)
                .parent()
                .map(|parent| parent.to_path_buf())
        })
        .unwrap_or_else(|| deliverables::drafts_dir(&state.app_data));
    platform::open_folder(&folder)?;
    Ok(json!({ "path": folder.to_string_lossy() }))
}

#[tauri::command]
pub fn get_memory(memory_id: String, state: State<'_, AppState>) -> Result<MemoryItem, String> {
    store(&state)?
        .get_memory(&memory_id)
        .cloned()
        .ok_or_else(|| "That memory file is not available.".to_string())
}

#[tauri::command]
pub fn list_routines(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(store(&state)?.routines())
}

#[tauri::command]
pub fn search(query: String, state: State<'_, AppState>) -> Result<Value, String> {
    let guard = store(&state)?;
    Ok(search_engine::search(&guard, &query))
}

#[tauri::command]
pub fn selftest_mode(state: State<'_, AppState>) -> Value {
    json!({
        "active": state.selftest.is_some(),
        "name": state.selftest,
        "expect_daemon_state": state.expect_daemon_state,
    })
}

#[tauri::command]
pub fn selftest_data(state: State<'_, AppState>) -> Result<Value, String> {
    if state.selftest.is_none() {
        return Err("Selftest data is only available in selftest mode.".to_string());
    }
    let store = store(&state)?;
    let (private_id, private_title) = store
        .private_probe()
        .ok_or_else(|| "The private fixture is missing.".to_string())?;
    let mut queries = vec![private_title.clone()];
    queries.extend(
        private_title
            .split_whitespace()
            .map(|word| word.to_string()),
    );
    queries.push("invoice".to_string());
    Ok(json!({
        "private_id": private_id,
        "private_title": private_title,
        "queries": queries,
        "ask": store.selftest_ask(),
        "run_id": std::env::var("HUTCH_SELFTEST_RUN_ID").ok(),
        "spend_per_run_cap": std::env::var("HUTCH_SELFTEST_PER_RUN_CAP").ok(),
        "presence_state": std::env::var("HUTCH_SELFTEST_PRESENCE_STATE").ok(),
        "provider_key": std::env::var("HUTCH_SELFTEST_PROVIDER_KEY").ok(),
        "provider_id": std::env::var("HUTCH_SELFTEST_PROVIDER").ok(),
        "provider_model": std::env::var("HUTCH_SELFTEST_PROVIDER_MODEL").ok(),
        "workspace": std::env::var("HUTCH_SELFTEST_WORKSPACE").ok(),
        "telegram_chat": std::env::var("HUTCH_SELFTEST_TELEGRAM_CHAT").ok(),
        "email_chat": std::env::var("HUTCH_SELFTEST_EMAIL_CHAT").ok(),
        "approval_id": std::env::var("HUTCH_SELFTEST_APPROVAL_ID").ok(),
        "file_id": std::env::var("HUTCH_SELFTEST_FILE_ID").ok(),
        "attach_path": std::env::var("HUTCH_SELFTEST_ATTACH_PATH").ok(),
    }))
}

#[tauri::command]
pub fn selftest_report(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    passed: bool,
    steps: Vec<String>,
    details: Value,
) -> Result<(), String> {
    if state.selftest.is_none() {
        return Err("Selftest reporting is only available in selftest mode.".to_string());
    }
    selftest::report(&app, &name, passed, steps, details);
    Ok(())
}

#[tauri::command]
pub fn shell_first_frame(app: AppHandle, at: f64) {
    crate::frame::received_first_frame(&app, at);
}
