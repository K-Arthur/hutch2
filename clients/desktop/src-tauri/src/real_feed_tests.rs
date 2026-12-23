use super::*;

#[test]
fn instructions_save_versions_and_restore() {
    let dir = std::env::temp_dir().join(format!("hutch-feed-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(feed_view(None, &dir)["first_run"], true);
    save_instructions(&dir, "## What to find\n- Rust jobs\n", "First").expect("save 1");
    std::thread::sleep(Duration::from_millis(20));
    let second =
        save_instructions(&dir, "## What to find\n- Local-first jobs\n", "Second").expect("save 2");
    assert!(!second["versions"].as_array().unwrap().is_empty());
    assert_eq!(feed_view(None, &dir)["first_run"], false);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn plain_lines_are_instructions_and_headings_are_not() {
    let dir = std::env::temp_dir().join(format!("hutch-feed-plain-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    save_instructions(&dir, "Design jobs near me", "Initial feed setup").expect("save");
    let view = feed_view(None, &dir);
    assert_eq!(view["interests"], json!(["Design jobs near me"]));
    assert_eq!(view["instructions"], "Design jobs near me");
    save_instructions(
        &dir,
        "## What to find\n- Rust jobs\nFree meetups\n\n* Giveaways\n",
        "",
    )
    .expect("save mixed");
    assert_eq!(
        feed_view(None, &dir)["interests"],
        json!(["Rust jobs", "Free meetups", "Giveaways"])
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn look_label_is_a_time_or_says_no_look_happened() {
    assert_eq!(look_label(None), "Not run yet");
    assert_eq!(look_label(Some("")), "Not run yet");
    assert_ne!(look_label(Some("2026-12-23T07:00:00Z")), "Ready");
    assert_ne!(look_label(Some("2026-12-23T07:00:00Z")), "Not run yet");
}
