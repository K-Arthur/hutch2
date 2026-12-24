mod support;

use hutch_tui::app::App;
use hutch_tui::events::AppEvent;
use hutch_tui::model::Problem;
use hutch_tui::work::parse_rfc3339_secs;
use support::t3::{press, wired};
use support::t5::*;
use support::t5_data::*;

fn check_frame(app: &App, width: usize, height: usize, needles: &[&str]) -> String {
    let full = assert_frame_size(app, width, height);
    assert!(
        !full.contains('…'),
        "frame clipped text at {width}x{height}\n{full}"
    );
    for needle in needles {
        assert!(full.contains(needle), "missing {needle:?}\n{full}");
    }
    full
}

fn assert_no_fixture_content(full: &str) {
    for fixture in [
        "Shopify",
        "Northwind",
        "Whitecaps",
        "Design jobs, free meetups",
        "receipts-nov.pdf",
        "LlamaIndex",
    ] {
        assert!(!full.contains(fixture), "fixture leaked: {fixture}\n{full}");
    }
}

#[test]
fn settings_screen_renders_real_store_state_at_both_frames() {
    let mut app = t5_app("settings-frame");
    write_approvals_settings(&app.app_data, false);
    app.open_settings();
    let wide_needles = [
        "Settings · General",
        "1 General",
        "2 Models",
        "3 Providers",
        "4 Themes",
        "APPROVALS & SPEND",
        "Spend caps",
        "per-run $0.50",
        "per-day $2.00",
        "Approvals batching",
        "low-risk approvals batched: off",
        "desktop/approvals-settings.json",
        "Notifications",
        "no desktop or daemon store",
        "Sync",
        "not in this build",
        "DATA & SAFETY",
        "Data location",
        "Export everything",
        "Delete everything",
        "explicit save",
    ];
    check_frame(&app, 120, 40, &wide_needles);
    let compact_needles = [
        "Settings · General",
        "1 General",
        "2 Models",
        "3 Providers",
        "4 Themes",
        "APPROVALS & SPEND",
        "Spend caps",
        "per-run $0.50",
        "Approvals batching",
        "low-risk approvals batched: off",
    ];
    check_frame(&app, 80, 24, &compact_needles);
}

#[test]
fn providers_screen_agrees_with_live_provider_and_router_records() {
    let mut app = t5_app("providers-frame");
    write_provider_fixture(&app.app_data);
    app.providers = Some(provider_keys_fixture());
    app.open_providers();
    let wide_needles = [
        "Settings · Providers & Keys",
        "CONFIGURED PROVIDERS · 2",
        "OpenRouter",
        "openrouter",
        "selected for runs",
        "api base: https://openrouter.ai/api/v1",
        "keychain:hutch/openrouter/default",
        "ZDR on",
        "provider limit $2.00",
        "hutch cap $0.50",
        "Ollama",
        "127.0.0.1:11434",
        "CURRENT ROUTING · router.json",
        "bot default → openrouter/deepseek-v4-flash",
        "rule trivial · cheap → openrouter/deepseek-v4-flash",
        "rule hard · frontier → openrouter/claude-haiku-4.5",
        "AVAILABLE MODELS",
        "deepseek-v4-flash",
        "claude-haiku-4.5",
        "llama3.2:3b",
        "CREDENTIAL ACTIONS · daemon",
        "ZDR stays desktop-only",
    ];
    check_frame(&app, 120, 40, &wide_needles);
    let compact_needles = [
        "Settings · Providers & Keys",
        "1 General",
        "3 Providers",
        "CONFIGURED PROVIDERS · 2",
    ];
    check_frame(&app, 80, 24, &compact_needles);
}

#[test]
fn routines_screen_shows_schedule_trigger_watcher_skips_and_digest() {
    let mut app = t5_app("routines-frame");
    write_store_records(&app.app_data, &routine_records());
    write_watchers_config(&app.app_data);
    app.bots.push(routine_bot());
    app.update(AppEvent::Digest(Ok(digest_value())));
    app.open_routines_at(parse_rfc3339_secs("2026-12-16T13:00:00Z").expect("fixed clock"));
    let wide_needles = [
        "Routines",
        "pauses stop schedules and triggers on that assistant",
        "Morning brief",
        "cron 0 7 * * * · America/Vancouver",
        "next: 2026-12-16T14:00:00Z",
        "last: skipped · skipped (bot_busy)",
        "existing run run-busy",
        "event trigger · webhook /hooks/job",
        "Watch docs",
        "watcher · folder watched",
        "DIGEST · 2026-12-16T07:00:00 America/Vancouver",
        "digest:2026-12-16T14:00:00Z",
        "spend unknown",
        "state: active · p pauses this assistant",
    ];
    check_frame(&app, 120, 40, &wide_needles);
    let compact_needles = [
        "Routines",
        "pauses stop schedules and triggers on that assistant",
        "DIGEST · 2026-12-16T07:00:00",
        "Morning brief",
        "cron 0 7 * * * · America/Vancouver",
        "last: skipped · skipped (bot_busy)",
    ];
    check_frame(&app, 80, 24, &compact_needles);
}

#[test]
fn files_screen_renders_sidecar_prompt_sources_and_state() {
    let mut app = t5_app("files-frame");
    write_drafts_fixture(&app.app_data);
    app.open_files();
    let needles = [
        "Files",
        "Overnight review.md",
        "Draft",
        "93 B",
        "needs-you",
        "Mail",
        "Review the overnight inbox",
        "write_file notes.txt (seq 12)",
        "shell echo hello",
        "seq 16",
        "export desktop",
        "reveal desktop",
    ];
    check_frame(&app, 120, 40, &needles);
    check_frame(&app, 80, 24, &needles);
}

#[test]
fn feed_renders_only_real_brief_watcher_digest_and_approval_records() {
    let mut app = feed_app();
    load_brief(&mut app, brief_value());
    let wide_needles = [
        "Feed",
        "LOOKED AT 2026-12-16T14:00:05Z",
        "NEXT LOOK",
        "today $0.31 of $2.00",
        "NEEDS YOU · 1",
        "NEW FOR YOU · 1",
        "OVERNIGHT RUN · 1",
        "Waiting approval a-1",
        "action write · write_file",
        "folder watched-docs: added fresh.txt",
        "watcher watched-docs",
        "Overnight run run-sched (alpha) ended failed.",
        "source · transcript record #11",
        "WHAT HUTCH LOOKS FOR",
        "folder docs · watched",
        "STANDING RULES",
        "1 created,",
        "0 used, 0 expired, 1",
        "STOPPED SHOWING",
        "No stopped sources yet",
    ];
    let wide = check_frame(&app, 120, 40, &wide_needles);
    assert_no_fixture_content(&wide);
    assert!(!wide.contains("run-private"), "{wide}");
    assert!(!wide.contains("private salary"), "{wide}");
    assert!(!wide.contains("private"), "{wide}");
    let compact_needles = [
        "Feed",
        "LOOKED AT 2026-12-16T14:00:05Z",
        "NEEDS YOU · 1",
        "Waiting approval a-1",
        "NEW FOR YOU · 1",
    ];
    let compact = check_frame(&app, 80, 24, &compact_needles);
    assert!(!compact.contains("run-private"), "{compact}");
    assert!(!compact.contains("private"), "{compact}");
}

#[test]
fn feed_why_panel_and_first_run_are_honest_at_both_frames() {
    let mut app = feed_app();
    load_brief(&mut app, brief_value());
    app.work.feed_why_open = true;
    let needles = [
        "WHY THIS IS IN YOUR FEED",
        "YOU ASKED FOR",
        "instructions loading from",
        "WHERE HUTCH FOUND IT",
        "WHY IT MATCHED",
        "RECORDED COST",
    ];
    let wide = check_frame(&app, 120, 40, &needles);
    assert!(!wide.contains("private"), "{wide}");
    let compact = check_frame(&app, 80, 24, &["WHY THIS IS IN YOUR FEED", "YOU ASKED FOR"]);
    assert!(!compact.contains("private"), "{compact}");

    let mut empty = feed_app();
    empty.open_feed();
    empty.update(AppEvent::Brief(Err(Problem {
        status: 404,
        code: "brief_not_ready".into(),
        message: "no morning brief has been produced yet".into(),
        retryable: false,
    })));
    let first = [
        "Tell Hutch what to look for",
        "No morning brief has been produced yet",
        "Loading Feed instructions from the daemon",
    ];
    let wide = check_frame(&empty, 120, 40, &first);
    assert_no_fixture_content(&wide);
    let compact = check_frame(&empty, 80, 24, &first);
    assert_no_fixture_content(&compact);
}

#[test]
fn themes_screen_lists_all_eighteen_and_measures_the_selected_theme() {
    let mut app = t5_app("themes-frame");
    app.open_themes();
    let wide = check_frame(
        &app,
        120,
        40,
        &[
            "Settings · Themes",
            "THEMES · 18",
            "Hutch Dark",
            "Catppuccin Mocha",
            "Synthwave 84",
            "LIVE PREVIEW · Hutch Dark",
            "contrast text 17.03",
            "7.97",
            "6.14",
            "AA ✓",
            "SEMANTIC TOKEN ROLES",
            "ground #09090b",
            "primary #34d399",
        ],
    );
    assert!(wide.contains("active"), "{wide}");
    check_frame(
        &app,
        80,
        24,
        &[
            "Settings · Themes",
            "Hutch Dark",
            "PREVIEW",
            "contrast text 17.03",
            "SEMANTIC TOKEN ROLES",
        ],
    );
    app.work.themes_selected = 2;
    let selected = check_frame(
        &app,
        120,
        40,
        &[
            "PREVIEW · Dracula · enter applies",
            "contrast text 13.36",
            "7.77",
            "3.03",
            "ground #282a36",
            "primary #ff79c6",
        ],
    );
    assert!(!selected.contains("LIVE PREVIEW"), "{selected}");
}

#[test]
fn theme_switch_repaints_in_place_and_survives_restart() {
    let (mut app, _rx) = wired(t5_app("theme-restart"));
    app.open_themes();
    app.work.themes_selected = 2;
    press(&mut app, crossterm::event::KeyCode::Enter);
    assert_eq!(app.theme_index, 2);
    assert_eq!(app.theme().name, "Dracula");
    assert_eq!(app.notice.as_deref(), Some("Theme: Dracula"));
    let mut reloaded = t5_app("theme-restart-reload");
    reloaded.set_app_data(app.app_data.clone());
    assert_eq!(reloaded.theme().name, "Dracula");
    assert_eq!(reloaded.work.themes_selected, 2);
}
