mod approvals;
mod attachments;
mod brief;
mod bundled_engine;
mod channel;
mod channel_bytes;
mod channel_jobs;
mod commands;
mod commands_abc;
mod commands_account;
mod commands_computer;
mod commands_connect;
mod commands_creator_plan;
mod commands_export;
mod commands_export_files;
mod commands_mail;
mod commands_media;
mod commands_media_stream;
mod commands_pairing;
mod commands_preview;
mod commands_private;
mod commands_providers;
mod commands_registry;
mod commands_run;
mod commands_settings;
mod commands_spend;
mod commands_studio;
mod commands_vault;
mod commands_videogen;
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
#[cfg(windows)]
mod keychain_windows;
mod local_models;
mod media_limits;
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
mod real_hooks;
mod real_memory;
mod real_routine_edit;
mod real_routine_files;
mod real_routine_history;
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
mod starter;
mod status;
mod tasks;
mod telegram_pair;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};

use commands_registry::hutch_invoke_handler;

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
    pub media_stream: Mutex<Option<commands_media_stream::MediaStream>>,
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
        media_stream: Mutex::new(None),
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
            .invoke_handler(hutch_invoke_handler!())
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
            commands_media_stream::stop(&state.media_stream);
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
