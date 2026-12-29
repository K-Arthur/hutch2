use std::collections::BTreeMap;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tauri::State;

use crate::AppState;
use crate::channel::DaemonClient;
use crate::{
    attachments, files_view, preferences, real_bots, real_feed, real_memory, real_routines,
    real_rules,
};

fn client_opt(state: &AppState) -> Option<DaemonClient> {
    state.channel.lock().ok().and_then(|slot| slot.clone())
}

#[tauri::command(async)]
pub fn preferences_get(state: State<'_, AppState>) -> Result<Value, String> {
    let prefs = preferences::load_preferences(&state.app_data)?;
    serde_json::to_value(prefs).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn preferences_patch(patch: Value, state: State<'_, AppState>) -> Result<Value, String> {
    let renders_at_once = patch
        .pointer("/creator/max_parallel_renders")
        .and_then(Value::as_u64);
    let prefs = preferences::patch_preferences(&state.app_data, &patch)?;
    if renders_at_once.is_some() {
        crate::media_limits::write_max_jobs(&state.app_data, prefs.creator.max_parallel_renders)?;
    }
    serde_json::to_value(prefs).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn shortcuts_get(state: State<'_, AppState>) -> Result<Value, String> {
    let map = preferences::load_shortcuts(&state.app_data)?;
    Ok(json!({ "bindings": map }))
}

#[tauri::command(async)]
pub fn shortcuts_save(
    bindings: BTreeMap<String, Option<String>>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let saved = preferences::save_shortcuts(&state.app_data, &bindings)?;
    Ok(json!({ "bindings": saved }))
}

#[tauri::command(async)]
pub fn shortcuts_reset(state: State<'_, AppState>) -> Result<Value, String> {
    preferences::reset_shortcuts(&state.app_data)
}

#[tauri::command(async)]
pub fn bot_create(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_opt(&state);
    real_bots::create_bot(client.as_ref(), &state.app_data, &payload)
}

#[tauri::command(async)]
pub fn bot_update(
    bot_id: String,
    payload: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = client_opt(&state);
    real_bots::update_bot(client.as_ref(), &state.app_data, &bot_id, &payload)
}

#[tauri::command(async)]
pub fn standing_rules_list(state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_opt(&state);
    real_rules::list_standing_rules(client.as_ref())
}

#[tauri::command(async)]
pub fn standing_rule_edit(
    rule_id: String,
    patch: Value,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = client_opt(&state);
    real_rules::edit_standing_rule(client.as_ref(), &rule_id, &patch)
}

#[tauri::command(async)]
pub fn standing_rule_revoke(rule_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_opt(&state);
    real_rules::revoke_standing_rule(client.as_ref(), &rule_id)
}

#[tauri::command(async)]
pub fn skills_list(state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_opt(&state);
    real_rules::list_skills(client.as_ref(), &state.app_data)
}

#[tauri::command(async)]
pub fn skill_get(skill_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_opt(&state);
    real_rules::get_skill(client.as_ref(), &skill_id)
}

#[tauri::command(async)]
pub fn ready_made_list(state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_opt(&state);
    real_rules::list_ready_made(client.as_ref())
}

#[tauri::command(async)]
pub fn ready_made_add(id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_opt(&state);
    real_rules::add_ready_made(client.as_ref(), &id)
}

#[tauri::command(async)]
pub fn skill_pass_gate(
    skill_id: String,
    digest: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = client_opt(&state);
    real_rules::pass_skill_gate(client.as_ref(), &skill_id, &digest)
}

#[tauri::command(async)]
pub fn skills_reload(state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_opt(&state);
    real_rules::reload_skills(client.as_ref())
}

#[tauri::command(async)]
pub fn skill_set_enabled(
    skill_id: String,
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = client_opt(&state);
    real_rules::set_skill_enabled(client.as_ref(), &skill_id, enabled)
}

#[tauri::command(async)]
pub fn skill_activate(skill_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_opt(&state);
    real_rules::activate_skill(client.as_ref(), &skill_id)
}

#[tauri::command(async)]
pub fn skill_read_reference(
    skill_id: String,
    path: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = client_opt(&state);
    real_rules::read_skill_reference(client.as_ref(), &skill_id, &path)
}

#[tauri::command(async)]
pub fn coding_diff_get(run_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_opt(&state);
    real_rules::get_coding_diff(client.as_ref(), &run_id)
}

#[tauri::command(async)]
pub fn coding_diff_action(
    run_id: String,
    action: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = client_opt(&state);
    real_rules::coding_diff_action(client.as_ref(), &run_id, &action)
}

#[tauri::command(async)]
pub fn feed_instructions_get(state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_opt(&state);
    real_feed::get_instructions(client.as_ref(), &state.app_data)
}

#[tauri::command(async)]
pub fn feed_instructions_save(
    content: String,
    note: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = client_opt(&state);
    real_feed::save_instructions(client.as_ref(), &content, note.as_deref().unwrap_or(""))
}

#[tauri::command(async)]
pub fn feed_version_restore(
    version_id: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = client_opt(&state);
    real_feed::restore_version(client.as_ref(), &version_id)
}

#[tauri::command(async)]
pub fn feed_mute_source(
    source: String,
    muted: bool,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let next = real_feed::mute_source(&state.app_data, &source, muted)?;
    serde_json::to_value(next).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn feed_dismiss(card_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let next = real_feed::dismiss_card(&state.app_data, &card_id)?;
    serde_json::to_value(next).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn routine_create(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_opt(&state);
    real_routines::create_routine(client.as_ref(), &state.app_data, &payload)
}

#[tauri::command(async)]
pub fn routine_toggle(
    routine_id: String,
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let client = client_opt(&state);
    real_routines::toggle_routine(client.as_ref(), &state.app_data, &routine_id, enabled)
}

#[tauri::command(async)]
pub fn routine_run(routine_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_opt(&state);
    crate::real_routine_files::run_routine(client.as_ref(), &state.app_data, &routine_id)
}

fn routine_client(state: &State<'_, AppState>) -> Result<crate::channel::DaemonClient, String> {
    client_opt(state).ok_or_else(|| {
        "The Hutch engine is stopped. Start the engine to change a routine.".to_string()
    })
}

#[tauri::command(async)]
pub fn routine_get(routine_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    crate::real_routine_edit::get(&routine_client(&state)?, &routine_id)
}

#[tauri::command(async)]
pub fn routine_preview(form: Value, state: State<'_, AppState>) -> Result<Value, String> {
    crate::real_routine_edit::preview(&routine_client(&state)?, &form)
}

#[tauri::command(async)]
pub fn hook_view(
    bot_id: String,
    path: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    crate::real_hooks::hook_view(&routine_client(&state)?, &bot_id, &path)
}

/// The answer carries the new token once; nothing on this side keeps it.
#[tauri::command(async)]
pub fn hook_issue(
    bot_id: String,
    path: String,
    key: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    crate::real_hooks::issue_token(&routine_client(&state)?, &bot_id, &path, &key)
}

#[tauri::command(async)]
pub fn hook_revoke(
    bot_id: String,
    path: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    crate::real_hooks::revoke_token(&routine_client(&state)?, &bot_id, &path)
}

#[tauri::command(async)]
pub fn routine_history(routine_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    crate::real_routine_history::history(&routine_client(&state)?, &routine_id)
}

#[tauri::command(async)]
pub fn routine_run_detail(
    routine_id: String,
    firing: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    crate::real_routine_history::run_detail(&routine_client(&state)?, &routine_id, &firing)
}

#[tauri::command(async)]
pub fn routine_save(form: Value, state: State<'_, AppState>) -> Result<Value, String> {
    crate::real_routine_edit::save(&routine_client(&state)?, &form)
}

#[tauri::command(async)]
pub fn memory_save(
    memory_id: String,
    content: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    real_memory::save_memory(&state.app_data, &memory_id, &content)
}

#[tauri::command(async)]
pub fn memory_open(memory_id: String, state: State<'_, AppState>) -> Result<Value, String> {
    real_memory::open_memory(&state.app_data, &memory_id)
}

#[tauri::command(async)]
pub fn channels_list(state: State<'_, AppState>) -> Value {
    crate::real_channels::list_channels(&state.app_data)
}

#[tauri::command(async)]
pub fn channel_save(payload: Value, state: State<'_, AppState>) -> Result<Value, String> {
    crate::real_channels::save_channel(&state.app_data, &payload)
}

/// Reads who said hello to the person's new Telegram bot, so the guide can
/// pair that account without asking for a numeric ID.
#[tauri::command(async)]
pub fn telegram_find_sender(token: String) -> Result<Value, String> {
    crate::telegram_pair::find_sender(&token)
}

#[tauri::command(async)]
pub fn models_catalog(state: State<'_, AppState>) -> Result<Value, String> {
    let client = client_opt(&state);
    real_rules::models_catalog(client.as_ref(), &state.app_data)
}

#[tauri::command(async)]
pub fn create_pasted_attachment(
    text: String,
    chat_id: String,
    chat_title: String,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let dir = state.app_data.join("desktop").join("pastes");
    fs::create_dir_all(&dir).map_err(|error| format!("cannot create paste dir: {error}"))?;
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let path = dir.join(format!("pasted-{ts}.txt"));
    fs::write(&path, text.as_bytes())
        .map_err(|error| format!("cannot write paste file: {error}"))?;
    let item = attachments::allow(
        &state.app_data,
        &path.to_string_lossy(),
        &chat_id,
        &chat_title,
    )?;
    Ok(json!(files_view::view_of(item)))
}
