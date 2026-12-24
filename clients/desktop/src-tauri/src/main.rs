mod approvals;
mod attachments;
mod brief;
mod channel;
mod channel_jobs;
mod commands;
mod commands_account;
mod commands_export;
mod commands_export_files;
mod commands_pairing;
mod commands_preview;
mod commands_private;
mod commands_run;
mod commands_settings;
mod commands_spend;
mod commands_voice;
mod commands_voice_stream;
mod commands_work;
#[cfg(test)]
mod config_tests;
#[cfg(test)]
mod daemon_mock;
mod daemon_service;
mod deliverables;
mod files_view;
mod frame;
mod keychain;
mod keychain_file;
mod local_models;
mod models;
mod onboarding;
mod paths;
mod platform;
mod practice;
mod practice_acp;
mod preferences;
mod presence;
mod preview;
mod provider_catalog;
mod provider_setup;
mod real_activity;
mod real_bots;
mod real_bots_payload;
mod real_bots_view;
mod real_channels;
mod real_chats;
mod real_chats_cache;
mod real_chats_user;
mod real_chats_views;
mod real_feed;
mod real_memory;
mod real_routines;
mod real_rules;
mod real_search;
mod screen_reader;
mod selftest;
mod service;
mod settings;
mod settings_delete;
mod settings_export;
mod settings_export_files;
mod settings_export_transcripts;
mod settings_memory;
mod settings_providers;
mod settings_providers_store;
mod setup;
mod spend;
mod status;
mod tasks;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};

pub struct AppState {
    pub app_data: PathBuf,
    pub selftest: Option<String>,
    pub expect_daemon_state: Option<String>,
    pub channel: Mutex<Option<channel::DaemonClient>>,
    pub service: Mutex<Option<daemon_service::DaemonService>>,
    pub service_error: Mutex<Option<String>>,
    pub connect_lock: Mutex<()>,
    pub connecting: AtomicBool,
    pub run_stream: Mutex<Option<commands_run::RunStream>>,
    pub voice_session_stream: Mutex<Option<commands_voice_stream::VoiceStream>>,
    pub voice_model_stream: Mutex<Option<commands_voice_stream::VoiceStream>>,
    pub voice_session_id: Mutex<Option<String>>,
    pub presence_wake: presence::Wake,
    pub presence_lock: Mutex<()>,
    pub practice: Mutex<Option<practice::PracticeSession>>,
    pub download: Arc<Mutex<local_models::DownloadState>>,
    pub preview: Arc<preview::PreviewManager>,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("acp") {
        practice_acp::run();
    }
    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("hutch-desktop {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print_help();
        return;
    }
    let app_data = arg_value(&args, "--app-data")
        .map(PathBuf::from)
        .unwrap_or_else(paths::app_data_dir);
    if handle_headless(&args, &app_data) {
        return;
    }
    let state = build_state(&args, &app_data);
    run_app(state, app_data);
}

fn handle_headless(args: &[String], app_data: &Path) -> bool {
    if args.iter().any(|arg| arg == "--status-json") {
        let view = status::read_status(app_data);
        println!(
            "{}",
            serde_json::to_string(&view).expect("the daemon view serializes")
        );
        return true;
    }
    if let Some(query) = arg_value(args, "--search-json") {
        let payload = real_search::search(None, app_data, &query);
        println!(
            "{}",
            serde_json::to_string(&payload).expect("the search response serializes")
        );
        return true;
    }
    false
}

fn build_state(args: &[String], app_data: &Path) -> AppState {
    keychain::configure(app_data);
    let selftest = arg_value(args, "--selftest");
    AppState {
        app_data: app_data.to_path_buf(),
        selftest,
        expect_daemon_state: arg_value(args, "--expect-daemon-state"),
        channel: Mutex::new(None),
        service: Mutex::new(None),
        service_error: Mutex::new(None),
        connect_lock: Mutex::new(()),
        connecting: AtomicBool::new(true),
        run_stream: Mutex::new(None),
        voice_session_stream: Mutex::new(None),
        voice_model_stream: Mutex::new(None),
        voice_session_id: Mutex::new(None),
        presence_wake: presence::Wake::new(),
        presence_lock: Mutex::new(()),
        practice: Mutex::new(None),
        download: Arc::new(Mutex::new(local_models::DownloadState::default())),
        preview: Arc::new(preview::PreviewManager::new()),
    }
}

macro_rules! build_hutch_app {
    ($state:expr, $selftest:expr, $app_data:expr) => {
        tauri::Builder::default()
            .manage($state)
            .invoke_handler(tauri::generate_handler![
                commands::daemon_status,
                commands_account::account_view,
                commands_account::account_refresh,
                commands::get_app_info,
                commands::list_chats,
                commands::get_chat,
                commands::send_message,
                commands::create_chat,
                commands::list_assistants,
                commands::get_assistant,
                commands::list_activity,
                commands::list_feed,
                commands::list_files,
                commands::get_file,
                commands::export_file,
                commands_export::export_session,
                commands_preview::file_preview_open,
                commands_preview::file_preview_close,
                commands_preview::file_preview_source,
                commands_preview::preview_open_external,
                commands_preview::preview_open_in_browser,
                commands::choose_attachment,
                commands::check_attachment,
                commands::allow_attachment,
                commands::open_hutch_folder,
                commands::get_memory,
                commands::list_routines,
                commands::search,
                commands::selftest_mode,
                commands::selftest_data,
                commands::selftest_report,
                commands::shell_stage,
                commands::shell_first_frame,
                brief::brief_view,
                brief::open_brief_source,
                commands_run::daemon_start,
                commands_run::daemon_stop,
                commands_run::daemon_retry,
                commands_run::create_run,
                commands_run::cancel_run,
                commands_run::decide_approval,
                commands_run::run_detail,
                commands_run::list_runs,
                commands_run::subscribe_run,
                commands_run::unsubscribe_run,
                commands_run::selftest_drop_run_stream,
                commands_voice::voice_status,
                commands_voice::voice_models,
                commands_voice::voice_install_model,
                commands_voice::voice_delete_model,
                commands_voice::voice_devices,
                commands_voice::voice_select_devices,
                commands_voice::voice_start_session,
                commands_voice::voice_stop_session,
                commands_voice::voice_mute,
                commands_voice::voice_interrupt,
                commands_voice::voice_mode,
                commands_voice::voice_talk,
                commands_voice::voice_snapshot,
                commands_voice::voice_subscribe_session,
                commands_voice::voice_unsubscribe_session,
                commands_voice::voice_subscribe_models,
                commands_voice::voice_unsubscribe_models,
                commands_private::private_model_preview,
                commands_private::private_model_options,
                commands_private::private_create_run,
                commands_private::private_approvals,
                selftest::selftest_marker,
                selftest::selftest_daemon_emit,
                selftest::selftest_resize_window,
                presence::presence_snapshot,
                commands_spend::spend_view,
                commands_spend::caps_view,
                commands_spend::set_caps,
                commands_settings::settings_view,
                commands_settings::settings_save_key,
                commands_settings::settings_remove_key,
                commands_settings::settings_test_key,
                commands_settings::subscription_status,
                commands_settings::subscription_sign_in,
                commands_settings::subscription_cancel_sign_in,
                commands_settings::subscription_sign_out,
                commands_settings::export_everything,
                commands_settings::delete_everything,
                commands_pairing::pairing_list,
                commands_pairing::pairing_start,
                commands_pairing::pairing_remove,
                approvals::approvals_view,
                approvals::set_approval_settings,
                approvals::approval_decide,
                onboarding::onboarding_status,
                onboarding::onboarding_options,
                onboarding::onboarding_connect_own_key,
                onboarding::onboarding_connect_plan_key,
                onboarding::onboarding_connect_local,
                onboarding::onboarding_local_detect,
                onboarding::onboarding_local_size,
                onboarding::onboarding_local_download,
                onboarding::onboarding_download_status,
                onboarding::onboarding_workspace_default,
                onboarding::onboarding_choose_workspace,
                onboarding::onboarding_set_workspace,
                onboarding::onboarding_permissions,
                onboarding::onboarding_practice_start,
                onboarding::onboarding_practice_status,
                onboarding::onboarding_skip,
                onboarding::onboarding_engine_start,
                onboarding::onboarding_first_run,
                onboarding::onboarding_complete,
                commands_private::window_close_or_hide,
                commands_private::app_quit_now,
                commands_work::preferences_get,
                commands_work::preferences_patch,
                screen_reader::screen_reader_detect,
                commands_work::shortcuts_get,
                commands_work::shortcuts_save,
                commands_work::shortcuts_reset,
                commands_work::bot_create,
                commands_work::bot_update,
                commands_work::standing_rules_list,
                commands_work::standing_rule_edit,
                commands_work::standing_rule_revoke,
                commands_work::skills_list,
                commands_work::skill_get,
                commands_work::skill_pass_gate,
                commands_work::coding_diff_get,
                commands_work::coding_diff_action,
                commands_work::feed_instructions_get,
                commands_work::feed_instructions_save,
                commands_work::feed_version_restore,
                commands_work::feed_mute_source,
                commands_work::feed_dismiss,
                commands_work::routine_create,
                commands_work::routine_toggle,
                commands_work::memory_save,
                commands_work::memory_open,
                commands_work::channels_list,
                commands_work::channel_save,
                commands_work::models_catalog,
                commands_work::create_pasted_attachment,
            ])
            .setup(move |app| setup_app(app, $selftest.as_deref(), &$app_data))
            .build(tauri::generate_context!())
            .expect("error while building Hutch")
    };
}

fn run_app(state: AppState, app_data: PathBuf) {
    let selftest = state.selftest.clone();
    let app = build_hutch_app!(state, selftest, app_data);
    app.run(|handle, event| {
        if let tauri::RunEvent::Exit = event {
            let state = handle.state::<AppState>();
            state.preview.shutdown();
            commands_run::shutdown(&state);
        }
    });
}

fn setup_app(
    app: &mut tauri::App,
    selftest: Option<&str>,
    app_data: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    frame::log("app: setup");
    if selftest.is_some()
        && std::env::var("HUTCH_SHELL_SELFTEST_VISIBLE").is_err()
        && let Some(window) = app.get_webview_window("main")
    {
        let _ = window.hide();
    }
    spawn_status_poll(app.handle().clone());
    service::start_channel(app.handle().clone(), app_data.to_path_buf());
    presence::start_monitor(app.handle().clone());
    Ok(())
}

fn spawn_status_poll(handle: AppHandle) {
    std::thread::spawn(move || {
        let mut last: Option<String> = None;
        loop {
            let view = {
                let state = handle.state::<AppState>();
                commands_run::daemon_view(&state)
            };
            let delay =
                if view.get("connection").and_then(|value| value.as_str()) == Some("connected") {
                    std::time::Duration::from_secs(60)
                } else {
                    std::time::Duration::from_secs(2)
                };
            let encoded = serde_json::to_string(&view).unwrap_or_default();
            if last.as_deref() != Some(encoded.as_str()) {
                let _ = handle.emit("daemon-status", &view);
                last = Some(encoded);
            }
            std::thread::sleep(delay);
        }
    });
}

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    let position = args.iter().position(|arg| arg == flag)?;
    args.get(position + 1).cloned()
}

fn print_help() {
    println!("Hutch desktop shell");
    println!();
    println!("  hutch-desktop [--app-data PATH]");
    println!("  hutch-desktop --status-json [--app-data PATH]");
    println!("  hutch-desktop --search-json QUERY [--app-data PATH]");
    println!("  hutch-desktop --selftest NAME [--expect-daemon-state STATE] [--app-data PATH]");
    println!("  hutch-desktop --version | --help");
    println!();
    println!("Channel: the desktop starts hutch-daemon and attaches on loopback HTTP;");
    println!("         HUTCH_DAEMON_URL + HUTCH_CHANNEL_TOKEN (or app-data/state/channel-token)");
    println!("         attach to an already running service instead.");
    println!();
    println!("Environment:");
    println!("  HUTCH_APP_DATA             app-data folder (default XDG_DATA_HOME/hutch)");
    println!("  HUTCH_DAEMON_URL           attach to an already running daemon URL");
    println!("  HUTCH_CHANNEL_TOKEN        bearer token for HUTCH_DAEMON_URL");
    println!("  HUTCH_DAEMON_BIN           path to hutch-daemon");
    println!("  HUTCH_ZEROCLAW_BIN         path to the pinned ZeroClaw binary");
    println!("  HUTCH_NO_DAEMON_SPAWN=1    skip spawning the daemon at startup");
    println!("  HUTCH_CREDENTIAL_STORE=file  store secrets in app-data/secrets/credentials.json");
    println!("  HUTCH_KEYCHAIN_SERVICE     keychain service name (default hutch)");
    println!("  HUTCH_DEFAULT_WORKSPACE    default workspace folder");
    println!("  HUTCH_PROVIDER             provider passed to the spawned daemon");
    println!("  HUTCH_MODEL                model passed to the spawned daemon");
    println!("  HUTCH_INITIAL_ROUTE        initial shell route hash");
    println!("  HUTCH_NO_BROWSER=1         do not open the browser for sign-in");
}
