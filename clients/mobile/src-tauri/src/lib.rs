//! The S3.1 Android push proof test screen.
//!
//! This is deliberately a test surface, not a designed app: registration
//! state, the remote notification path, lock-screen actions and the repeatable
//! test-approval trigger. It speaks only to the local daemon over the adb
//! reverse loopback transport. The native bridge in
//! `plugins/hutch-push` owns FCM receipt, display and the action receiver.

pub mod commands;
pub mod daemon_client;

use commands::ProofState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(hutch_push::init())
        .plugin(hutch_secure_storage::init())
        .manage(ProofState::default())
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running the Hutch push proof");
}
