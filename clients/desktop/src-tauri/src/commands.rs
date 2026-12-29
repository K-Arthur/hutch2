use crate::AppState;
use crate::attachments;
use crate::channel::DaemonClient;
use crate::deliverables;
use crate::files_view;
use crate::models::{ChatSummary, ChatView, SendResult};
use crate::platform;
use crate::selftest;
use crate::{
    real_activity, real_bots, real_chats, real_feed, real_memory, real_routines, real_search,
};
use serde_json::{Value, json};
use tauri::{AppHandle, State};

fn daemon_client(state: &AppState) -> Option<DaemonClient> {
    state.channel.lock().ok().and_then(|slot| slot.clone())
}

#[tauri::command(async)]
pub fn daemon_status(state: State<'_, AppState>) -> Value {
    crate::commands_run::daemon_view(&state)
}

#[tauri::command(async)]
pub fn get_app_info(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(json!({
        "name": "Hutch",
        "version": env!("CARGO_PKG_VERSION"),
        "app_data": state.app_data.to_string_lossy(),
        "initial_route": std::env::var("HUTCH_INITIAL_ROUTE").ok(),
        "selftest_active": state.selftest.is_some(),
        "onboarding": crate::setup::status(&state.app_data),
        "user": real_chats::real_user_info(&state.app_data),
        "spend": Value::Null,
    }))
}

#[tauri::command(async)]
pub fn list_chats(state: State<'_, AppState>) -> Result<Vec<ChatSummary>, String> {
    let client = daemon_client(&state);
    Ok(real_chats::list_chats(client.as_ref(), &state.app_data))
}

#[tauri::command(async)]
pub fn get_chat(chat_id: String, state: State<'_, AppState>) -> Result<ChatView, String> {
    let client = daemon_client(&state);
    real_chats::get_chat(client.as_ref(), &state.app_data, &chat_id)
}

#[tauri::command(async)]
pub fn send_message(
    chat_id: String,
    text: String,
    state: State<'_, AppState>,
) -> Result<SendResult, String> {
    let client = daemon_client(&state).ok_or_else(|| {
        "The Hutch engine is stopped. Start the engine to send a message.".to_string()
    })?;
    let run = client.post(
        "/v1/runs",
        Some(&json!({ "prompt": text, "bot_id": "default" })),
        std::time::Duration::from_secs(10),
    )?;
    let run_id = run
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or(&chat_id)
        .to_string();
    Ok(SendResult {
        chat_id: run_id,
        created: None,
    })
}

#[tauri::command(async)]
pub fn create_chat(
    assistant_id: String,
    state: State<'_, AppState>,
) -> Result<ChatSummary, String> {
    let client = daemon_client(&state);
    real_chats::create_chat(&state.app_data, &assistant_id, client.as_ref())
}

#[tauri::command(async)]
pub fn list_assistants(state: State<'_, AppState>) -> Result<Value, String> {
    let client = daemon_client(&state);
    Ok(Value::Array(real_bots::list_assistant_summaries(
        client.as_ref(),
        &state.app_data,
    )))
}

#[tauri::command(async)]
pub fn get_assistant(assistant_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let client = daemon_client(&state);
    let chats: Vec<Value> = real_chats::list_chats(client.as_ref(), &state.app_data)
        .into_iter()
        .filter(|chat| chat.assistant_id == assistant_id)
        .filter_map(|chat| serde_json::to_value(chat).ok())
        .collect();
    real_bots::get_assistant_view(client.as_ref(), &state.app_data, &assistant_id, chats)
}

#[tauri::command(async)]
pub fn list_activity(state: State<'_, AppState>) -> Result<Value, String> {
    let client = daemon_client(&state).ok_or_else(|| {
        "The Hutch daemon service is not connected. Choose Retry to start it.".to_string()
    })?;
    real_activity::list_activity(Some(&client), &state.app_data)
}

#[tauri::command(async)]
pub fn list_feed(state: State<'_, AppState>) -> Result<Value, String> {
    let client = daemon_client(&state).ok_or_else(|| {
        "The Hutch daemon service is not connected. Choose Retry to start it.".to_string()
    })?;
    Ok(real_feed::feed_view(Some(&client), &state.app_data))
}

#[tauri::command(async)]
pub fn list_files(
    filter: String,
    query: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = daemon_client(&state);
    let files = files_view::list_real(client.as_ref(), &state.app_data, &filter, &query)?;
    Ok(json!(files))
}

#[tauri::command(async)]
pub fn get_file(file_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let client = daemon_client(&state);
    files_view::get_real(client.as_ref(), &state.app_data, &file_id)?
        .map(|view| json!(view))
        .ok_or_else(|| "That file is not available.".to_string())
}

#[tauri::command(async)]
pub fn export_file(
    file_id: String,
    destination: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = daemon_client(&state);
    files_view::export_real(
        client.as_ref(),
        &state.app_data,
        &file_id,
        destination.as_deref(),
    )
}

#[tauri::command(async)]
pub fn choose_attachment(state: State<'_, AppState>) -> Result<Value, String> {
    let path = attachments::choose(&state.app_data)?;
    Ok(json!({ "path": path }))
}

#[tauri::command(async)]
pub fn check_attachment(path: String, state: State<'_, AppState>) -> Result<Value, String> {
    attachments::check(&state.app_data, &path)
}

#[tauri::command(async)]
pub fn allow_attachment(
    path: String,
    chat_id: String,
    chat_title: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let file = attachments::allow(&state.app_data, &path, &chat_id, &chat_title)?;
    Ok(json!(files_view::view_of(file)))
}

#[tauri::command(async)]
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

#[tauri::command(async)]
pub fn get_memory(memory_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    real_memory::get_memory(&state.app_data, &memory_id)
}

#[tauri::command(async)]
pub fn list_routines(state: State<'_, AppState>) -> Result<Value, String> {
    // With Hutch stopped the list is read from disk and cannot be changed
    // (Figma AJ01), rather than not shown at all.
    let client = daemon_client(&state);
    real_routines::list_routines(client.as_ref(), &state.app_data)
}

#[tauri::command(async)]
pub fn search(query: String, state: State<'_, AppState>) -> Result<Value, String> {
    let client = daemon_client(&state);
    Ok(real_search::search(
        client.as_ref(),
        &state.app_data,
        &query,
    ))
}

#[tauri::command(async)]
pub fn selftest_mode(state: State<'_, AppState>) -> Value {
    json!({
        "active": state.selftest.is_some(),
        "name": state.selftest,
        "expect_daemon_state": state.expect_daemon_state,
    })
}

#[tauri::command(async)]
pub fn selftest_data(state: State<'_, AppState>) -> Result<Value, String> {
    if state.selftest.is_none() {
        return Err("Selftest data is only available in selftest mode.".to_string());
    }
    Ok(json!({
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
        "preview_file_id": std::env::var("HUTCH_SELFTEST_PREVIEW_FILE_ID").ok(),
        "attach_path": std::env::var("HUTCH_SELFTEST_ATTACH_PATH").ok(),
        "screen_reader": std::env::var("HUTCH_SELFTEST_SCREEN_READER").ok(),
    }))
}

#[tauri::command(async)]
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

#[tauri::command(async)]
pub fn shell_stage(name: String, at: f64) {
    crate::frame::stage(&name, at);
}

#[tauri::command(async)]
pub fn shell_first_frame(app: AppHandle, at: f64) {
    crate::frame::received_first_frame(&app, at);
}
