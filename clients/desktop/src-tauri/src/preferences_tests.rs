use super::*;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hutch-prefs-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[test]
fn preferences_round_trip_and_patch() {
    let dir = temp_dir("rt");
    let defaults = load_preferences(&dir).expect("defaults");
    assert_eq!(defaults.appearance.theme, "system");
    assert_eq!(defaults.appearance.screen_reader, "auto");
    assert!(defaults.general.keep_running_on_close);
    assert!(defaults.creator.require_approval);
    assert_eq!(defaults.creator.missed_schedule, "prompt");
    assert_eq!(defaults.creator.hw_encoding, "auto");
    let patched = patch_preferences(
        &dir,
        &json!({
            "appearance": { "theme": "light", "contrast": "more", "density": "compact" },
            "models": { "run_mode": "local_only" },
            "creator": { "require_approval": true, "missed_schedule": "grace_window", "hw_encoding": "nvenc" }
        }),
    )
    .expect("patch");
    assert_eq!(patched.appearance.theme, "light");
    assert_eq!(patched.appearance.contrast, "more");
    assert_eq!(patched.appearance.density, "compact");
    assert_eq!(patched.appearance.text_size, "default");
    assert_eq!(patched.models.run_mode, "local_only");
    assert_eq!(patched.creator.missed_schedule, "grace_window");
    assert_eq!(patched.creator.hw_encoding, "nvenc");
    let reloaded = load_preferences(&dir).expect("reload");
    assert_eq!(reloaded, patched);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn invalid_preference_is_rejected() {
    let dir = temp_dir("invalid");
    let err = patch_preferences(&dir, &json!({ "appearance": { "theme": "neon" } }))
        .expect_err("must reject unknown theme");
    assert!(err.contains("invalid theme"));
    let missed = patch_preferences(&dir, &json!({ "creator": { "missed_schedule": "yolo" } }))
        .expect_err("must reject unknown missed_schedule");
    assert!(missed.contains("invalid missed_schedule"));
    let hw = patch_preferences(&dir, &json!({ "creator": { "hw_encoding": "quantum" } }))
        .expect_err("must reject unknown hw_encoding");
    assert!(hw.contains("invalid hw_encoding"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn screen_reader_accepts_only_auto_on_off_and_round_trips() {
    let dir = temp_dir("screen-reader");
    for value in ["auto", "on", "off"] {
        let patched = patch_preferences(&dir, &json!({ "appearance": { "screen_reader": value } }))
            .expect("accepted screen reader mode");
        assert_eq!(patched.appearance.screen_reader, value);
        let reloaded = load_preferences(&dir).expect("reload screen reader mode");
        assert_eq!(reloaded.appearance.screen_reader, value);
    }
    let err = patch_preferences(
        &dir,
        &json!({ "appearance": { "screen_reader": "sometimes" } }),
    )
    .expect_err("must reject unknown screen reader mode");
    assert!(err.contains("invalid screen_reader"), "{err}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn shortcuts_save_and_reset() {
    let dir = temp_dir("keys");
    let mut map = BTreeMap::new();
    map.insert("search".to_string(), Some("Mod+1".to_string()));
    map.insert("nav_feed".to_string(), None);
    save_shortcuts(&dir, &map).expect("save");
    assert_eq!(load_shortcuts(&dir).expect("load"), map);
    reset_shortcuts(&dir).expect("reset");
    assert!(load_shortcuts(&dir).expect("after reset").is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn video_editor_defaults_test_at_480p_first_with_two_renders_at_once() {
    let dir = temp_dir("video-editor");
    let defaults = load_preferences(&dir).expect("defaults");
    assert!(defaults.creator.draft_first);
    assert_eq!(defaults.creator.max_parallel_renders, 2);
    let patched = patch_preferences(
        &dir,
        &json!({ "creator": { "draft_first": false, "max_parallel_renders": 4 } }),
    )
    .expect("patch");
    assert!(!patched.creator.draft_first);
    assert_eq!(patched.creator.max_parallel_renders, 4);
    assert_eq!(
        patched.creator.hw_encoding, "auto",
        "other creator settings are untouched"
    );
    for bad in [0, 5, 64] {
        let err = patch_preferences(&dir, &json!({ "creator": { "max_parallel_renders": bad } }))
            .expect_err("renders at once must be 1 to 4");
        assert!(err.contains("invalid max_parallel_renders"), "{err}");
    }
    let _ = fs::remove_dir_all(&dir);
}
