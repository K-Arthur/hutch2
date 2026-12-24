use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn scratch(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    // The clock alone is not unique across parallel tests.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "hutch-secret-file-{name}-{}-{nanos}-{sequence}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("scratch");
    dir
}

#[test]
fn stores_updates_lists_and_removes_with_owner_only_permissions() {
    let dir = scratch("roundtrip");
    assert_eq!(
        lookup(Some(&dir), "hutch/openrouter").expect("lookup"),
        None
    );
    store(Some(&dir), "hutch/openrouter", "secret-one").expect("store");
    store(Some(&dir), "hutch/anthropic", "secret-two").expect("store second");
    store(Some(&dir), "hutch/openrouter", "secret-updated").expect("update");
    assert_eq!(
        lookup(Some(&dir), "hutch/openrouter").expect("lookup"),
        Some("secret-updated".to_string())
    );
    assert!(present(Some(&dir), "hutch/anthropic").expect("present"));
    assert!(remove(Some(&dir), "hutch/openrouter").expect("remove"));
    assert!(!remove(Some(&dir), "hutch/openrouter").expect("remove missing"));
    assert_eq!(
        lookup(Some(&dir), "hutch/openrouter").expect("lookup"),
        None
    );
    assert!(remove(Some(&dir), "hutch/anthropic").expect("remove last"));
    assert!(!dir.join(FILE_NAME).exists());
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn secret_file_is_0600_inside_a_0700_folder() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("modes");
    store(Some(&dir), "hutch/openrouter", "secret").expect("store");
    let folder = dir.join("secrets");
    let file = dir.join(FILE_NAME);
    assert_eq!(
        fs::metadata(&folder).expect("folder").permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(&file).expect("file").permissions().mode() & 0o777,
        0o600
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_files_fail_without_echoing_contents() {
    let dir = scratch("corrupt");
    let file = dir.join(FILE_NAME);
    fs::create_dir_all(file.parent().expect("parent")).expect("secrets dir");
    fs::write(&file, "{not-json secret-value").expect("write corrupt");
    let error = lookup(Some(&dir), "hutch/openrouter").expect_err("corrupt");
    assert!(!error.contains("secret-value"), "{error}");
    assert!(error.contains("not valid JSON"), "{error}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_stores_keep_every_slot_in_one_valid_file() {
    let dir = scratch("concurrent");
    let handles: Vec<_> = (0..8)
        .map(|index| {
            let root = dir.clone();
            std::thread::spawn(move || {
                let slot = format!("hutch/slot-{index}");
                let secret = format!("secret-{index}");
                store(Some(&root), &slot, &secret).expect("store");
            })
        })
        .collect();
    for handle in handles {
        handle.join().expect("thread");
    }
    for index in 0..8 {
        let slot = format!("hutch/slot-{index}");
        assert_eq!(
            lookup(Some(&dir), &slot).expect("lookup"),
            Some(format!("secret-{index}"))
        );
    }
    let text = fs::read_to_string(dir.join(FILE_NAME)).expect("file");
    assert!(json::parse(&text).is_ok(), "secret file stayed valid JSON");
    let _ = fs::remove_dir_all(&dir);
}
