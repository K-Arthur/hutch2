mod commands;
mod fixtures;
mod frame;
mod paths;
mod search;
mod selftest;
mod status;

use fixtures::FixtureStore;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub struct AppState {
    pub store: Mutex<FixtureStore>,
    pub app_data: PathBuf,
    pub selftest: Option<String>,
    pub expect_daemon_state: Option<String>,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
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
        let store = FixtureStore::load(false);
        println!(
            "{}",
            serde_json::to_string(&search::search(&store, &query))
                .expect("the search response serializes")
        );
        return true;
    }
    false
}

fn build_state(args: &[String], app_data: &Path) -> AppState {
    let empty = std::env::var("HUTCH_FIXTURES")
        .map(|value| value == "empty")
        .unwrap_or(false);
    AppState {
        store: Mutex::new(FixtureStore::load(empty)),
        app_data: app_data.to_path_buf(),
        selftest: arg_value(args, "--selftest"),
        expect_daemon_state: arg_value(args, "--expect-daemon-state"),
    }
}

fn run_app(state: AppState, app_data: PathBuf) {
    let selftest = state.selftest.clone();
    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            commands::daemon_status,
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
            commands::get_memory,
            commands::list_routines,
            commands::search,
            commands::selftest_mode,
            commands::selftest_data,
            commands::selftest_report,
            commands::shell_first_frame,
        ])
        .setup(move |app| {
            frame::log("app: setup");
            if selftest.is_some()
                && std::env::var("HUTCH_SHELL_SELFTEST_VISIBLE").is_err()
                && let Some(window) = app.get_webview_window("main")
            {
                let _ = window.hide();
            }
            spawn_status_poll(app.handle().clone(), app_data.clone());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Hutch");
}

fn spawn_status_poll(handle: AppHandle, app_data: PathBuf) {
    std::thread::spawn(move || {
        let mut last: Option<String> = None;
        loop {
            let view = status::read_status(&app_data);
            let encoded = serde_json::to_string(&view).unwrap_or_default();
            if last.as_deref() != Some(encoded.as_str()) {
                let _ = handle.emit("daemon-status", &view);
                last = Some(encoded);
            }
            std::thread::sleep(Duration::from_secs(1));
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
    println!("  hutch-desktop --search-json QUERY");
    println!("  hutch-desktop --selftest NAME [--expect-daemon-state STATE] [--app-data PATH]");
    println!();
    println!("Fixture modes: HUTCH_FIXTURES=empty clears feed, updates, files and routines.");
}
