use std::path::PathBuf;

use hutch_daemon::instance::{self, Role};

use super::claim;

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("hutch-serve-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&path).expect("temp dir");
    path
}

#[test]
fn a_held_folder_is_a_failure_with_its_own_status_and_the_message() {
    let dir = folder("held");
    let _holder = instance::acquire(&dir, Role::Serve).expect("the holder");
    let failure = claim(&dir).err().expect("the folder is held");
    assert_eq!(failure.code, instance::OCCUPIED_EXIT);
    assert!(
        failure.message.contains("already serving"),
        "{}",
        failure.message
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_free_folder_is_taken() {
    let dir = folder("free");
    assert!(claim(&dir).is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}
