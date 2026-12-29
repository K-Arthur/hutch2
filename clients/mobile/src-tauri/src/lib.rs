//! The S3.4 mobile shell and chat.
//!
//! The native bridge plugins, S3.2 pairing and S3.3 device key carry over
//! unchanged. Shell commands speak only to the local daemon over the adb
//! reverse loopback transport; the webview never receives the channel token.

pub mod approvals;
pub mod c1;
mod c1_picture;
pub mod commands;
pub mod cursors;
pub mod daemon_client;
pub mod outbox;
pub mod session;
pub mod shell;
pub mod sse;
pub mod surface_model;
pub mod surfaces;
pub mod watch;

use commands::ProofState;
use watch::WatchState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(hutch_push::init())
        .plugin(hutch_secure_storage::init())
        .manage(ProofState::default())
        .manage(WatchState::default())
        .setup(|app| {
            surfaces::start(app.handle().clone());
            outbox::dispatch::start(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::configure_bridge,
            commands::pair_phone,
            commands::register_push,
            commands::registration_state,
            commands::register_device,
            commands::trigger_test_approval,
            commands::decide,
            commands::show_approval_notification,
            commands::last_action_result,
            approvals::get_approval,
            approvals::get_approval_screenshot,
            approvals::decide_in_app,
            approvals::create_practice_approval,
            approvals::take_pending_approval,
            surfaces::take_surface_route,
            shell::shell_state,
            shell::list_bots,
            shell::list_runs,
            shell::get_run_detail,
            shell::send_message,
            shell::cancel_run,
            shell::daemon_status,
            shell::watch_run,
            shell::unwatch_run,
            shell::unpair_phone,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the Hutch mobile shell");
}
