#[path = "support/mod.rs"]
mod support;
use hutch_daemon::bots::config as bot_config;
use hutch_daemon::bots::config::{BotConfig, MemoryConfig, Schedule};
use hutch_daemon::json::Json;
use hutch_daemon::skills::{self, SkillSession, gate};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::paths;
use std::path::Path;
use support::TestDir;
fn open_store(app_data: &Path) -> Store {
    Store::open(paths::transcript_path(app_data)).expect("store")
}
fn write_skill(root: &Path, id: &str, skill_md: &str, files: &[(&str, &str)]) {
    let dir = root.join(id);
    std::fs::create_dir_all(&dir).expect("skill dir");
    std::fs::write(dir.join("SKILL.md"), skill_md).expect("SKILL.md");
    for (relative, text) in files {
        let target = dir.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).expect("parent");
        }
        std::fs::write(target, text).expect("skill file");
    }
}
fn simple_md(id: &str, body: &str) -> String {
    format!(
        "---\nname: {id}\ndescription: {id} helper\nallowed-tools: studio_platforms\n---\n\n{body}\n"
    )
}
fn bot(id: &str, tools: &[&str]) -> BotConfig {
    BotConfig {
        id: id.to_string(),
        name: format!("Bot {id}"),
        face: "resident".to_string(),
        job_description: "jobs".to_string(),
        persona: "persona".to_string(),
        tools: tools.iter().map(|tool| tool.to_string()).collect(),
        workspace: format!("work/{id}"),
        schedule: Schedule::Manual,
        triggers: Vec::new(),
        memory: MemoryConfig::default(),
        origin: Default::default(),
        delegates: Vec::new(),
        allowed_domains: Vec::new(),
    }
}
fn gate_skill(app_data: &Path, store: &Store, id: &str) {
    let skill = skills::load_skill(app_data, id).expect("load");
    gate::pass_gate(store, &skill, &skill.digest).expect("gate");
}
#[test]
fn layered_discovery_parses_frontmatter_and_prefers_workspace() {
    let dir = TestDir::new("skills-discovery");
    let app_data = dir.app_data();
    let workspace = dir.path().join("workspace");
    let home = dir.path().join("home");
    let ws_root = workspace.join(".hutch/skills");
    let user_root = home.join(".hutch/skills");
    let app_root = app_data.join("skills");
    let meta = "---\nname: Alpha\ndescription: workspace alpha\ntriggers:\n  - clip\n  - edit\nrequired_mcps: [local-dry-run]\npreferred_capabilities: vision, video\nautonomy_defaults:\n  default: ask-before-publish\n  max_fix_rounds: 2\nallowed-tools: media_probe, studio_platforms\n---\n\nALPHA-WORKSPACE-BODY\n";
    write_skill(
        &ws_root,
        "alpha",
        meta,
        &[("references/guide.md", "GUIDE-ON-DEMAND")],
    );
    write_skill(&user_root, "alpha", &simple_md("alpha", "USER-ALPHA"), &[]);
    write_skill(&user_root, "beta", &simple_md("beta", "USER-BETA"), &[]);
    write_skill(&app_root, "gamma", &simple_md("gamma", "APP-GAMMA"), &[]);
    let loaded = skills::load_skills_with(&app_data, Some(&workspace), Some(&home)).expect("load");
    let find = |id: &str| loaded.iter().find(|skill| skill.id == id).cloned();
    let alpha = find("alpha").expect("alpha");
    assert_eq!(alpha.source, skills::SkillSource::Workspace);
    assert_eq!(alpha.description.as_deref(), Some("workspace alpha"));
    assert_eq!(alpha.triggers, vec!["clip", "edit"]);
    assert_eq!(alpha.required_mcps, vec!["local-dry-run"]);
    assert_eq!(alpha.preferred_capabilities, vec!["vision", "video"]);
    let defaults = alpha.autonomy_defaults.as_ref().expect("defaults");
    assert_eq!(
        defaults.get("default").and_then(Json::as_str),
        Some("ask-before-publish")
    );
    assert_eq!(
        defaults.get("max_fix_rounds").and_then(Json::as_i64),
        Some(2)
    );
    assert!(alpha.instructions.contains("ALPHA-WORKSPACE-BODY"));
    assert_eq!(
        find("beta").expect("beta").source,
        skills::SkillSource::User
    );
    assert_eq!(
        find("gamma").expect("gamma").source,
        skills::SkillSource::AppData
    );
    let builtin = find("creator-edit-video").expect("builtin");
    assert_eq!(builtin.source, skills::SkillSource::Builtin);
    assert!(builtin.required_mcps.is_empty());
    assert!(!builtin.triggers.is_empty());
    let guide = skills::read_skill_bytes(&builtin, "references/edit-playbook.md")
        .expect("builtin reference");
    assert!(
        String::from_utf8(guide)
            .expect("utf8")
            .contains("Edit playbook")
    );
}

struct NotesFixture {
    _dir: TestDir,
    app_data: std::path::PathBuf,
    store: Store,
}
fn notes_fixture(name: &str) -> NotesFixture {
    let dir = TestDir::new(name);
    let app_data = dir.app_data();
    let root = app_data.join("skills");
    let md = "---\nname: Notes Helper\ndescription: Composes a note summary.\nwhen_to_use: A note needs summarising.\ntriggers: [notes, summarize]\nrequired_mcps: [local-dry-run]\npreferred_capabilities: [text]\nautonomy_defaults: {\"default\": \"ask-before-publish\"}\nallowed-tools: studio_platforms\n---\n\nFULL-INSTRUCTION-MARKER-9000 Do the workflow carefully.\n";
    write_skill(
        &root,
        "notes",
        md,
        &[
            ("references/guide.md", "REFERENCE-GUIDE-MARKER"),
            ("assets/data.json", "{\"ok\":true}"),
        ],
    );
    std::fs::write(
        root.join("notes/references/binary.bin"),
        [0xffu8, 0xfe, 0x00],
    )
    .expect("binary");
    let store = open_store(&app_data);
    bot_config::save(&app_data, &bot("alpha", &["skill.notes"])).expect("alpha");
    bot_config::save(&app_data, &bot("beta", &["shell"])).expect("beta");
    NotesFixture {
        _dir: dir,
        app_data,
        store,
    }
}
#[test]
fn progressive_catalog_is_compact_and_omits_instructions() {
    let fixture = notes_fixture("skills-progressive-catalog");
    let before = skills::layer_for_bot(&fixture.app_data, &fixture.store, "alpha")
        .expect("layer before gate");
    assert!(!before.contains("Notes Helper"));
    gate_skill(&fixture.app_data, &fixture.store, "notes");
    let catalog = skills::catalog_json(&fixture.app_data, &fixture.store).expect("catalog");
    let text = catalog.to_string();
    assert!(text.contains("\"id\":\"notes\""));
    assert!(text.contains("\"triggers\":[\"notes\",\"summarize\"]"));
    assert!(text.contains("\"required_mcps\":[\"local-dry-run\"]"));
    assert!(text.contains("\"preferred_capabilities\":[\"text\"]"));
    assert!(text.contains("\"source\":\"app-data\""));
    assert!(text.contains("\"enabled\":true"));
    assert!(!text.contains("FULL-INSTRUCTION-MARKER-9000"));
    assert!(!text.contains("REFERENCE-GUIDE-MARKER"));
    let layer = skills::layer_for_bot(&fixture.app_data, &fixture.store, "alpha").expect("layer");
    assert!(layer.contains("- notes: Notes Helper — Composes a note summary."));
    assert!(layer.contains("triggers: notes,summarize"));
    assert!(layer.contains("mcps: local-dry-run"));
    assert!(!layer.contains("FULL-INSTRUCTION-MARKER-9000"));
    assert!(layer.len() <= 4096);
    assert!(
        skills::layer_for_bot(&fixture.app_data, &fixture.store, "beta")
            .expect("beta")
            .is_empty()
    );
}
#[test]
fn activation_and_reference_reads_are_on_demand() {
    let fixture = notes_fixture("skills-progressive-activate");
    let app_data = &fixture.app_data;
    let store = &fixture.store;
    gate_skill(app_data, store, "notes");
    let mut session = SkillSession::new();
    let active = session
        .activate(app_data, store, Some("alpha"), "notes")
        .expect("activate");
    assert!(active.instructions.contains("FULL-INSTRUCTION-MARKER-9000"));
    let read = session
        .read_reference(
            app_data,
            store,
            Some("alpha"),
            "notes",
            "references/guide.md",
        )
        .expect("reference");
    assert_eq!(read.text, "REFERENCE-GUIDE-MARKER");
    assert!(!read.truncated);
    let traversal = session
        .read_reference(app_data, store, Some("alpha"), "notes", "../SKILL.md")
        .expect_err("traversal refused");
    assert!(traversal.contains("skill_path_refused"), "{traversal}");
    let binary = session
        .read_reference(
            app_data,
            store,
            Some("alpha"),
            "notes",
            "references/binary.bin",
        )
        .expect_err("binary refused");
    assert!(binary.contains("skill_binary_refused"), "{binary}");
    let missing = session
        .read_reference(
            app_data,
            store,
            Some("alpha"),
            "notes",
            "references/nope.md",
        )
        .expect_err("missing refused");
    assert!(missing.contains("skill_path_refused"), "{missing}");
    let denied = SkillSession::new()
        .activate(app_data, store, Some("beta"), "notes")
        .expect_err("bot grant required");
    assert!(denied.contains("skill_denied"), "{denied}");
}
fn budget_fixture(name: &str) -> (TestDir, std::path::PathBuf, Store) {
    let dir = TestDir::new(name);
    let app_data = dir.app_data();
    let root = app_data.join("skills");
    for id in ["one", "two", "three", "four"] {
        write_skill(&root, id, &simple_md(id, "small body"), &[]);
    }
    let big_ref = "A".repeat(40 * 1024);
    write_skill(
        &root,
        "reader",
        &simple_md("reader", "reader body"),
        &[
            ("references/a.md", &big_ref),
            ("references/b.md", &big_ref),
            ("references/c.md", "small"),
        ],
    );
    write_skill(
        &root,
        "huge",
        &simple_md("huge", &"B".repeat(33 * 1024)),
        &[],
    );
    write_skill(
        &root,
        "refs",
        &simple_md("refs", "refs body"),
        &[
            ("references/1.md", "1"),
            ("references/2.md", "2"),
            ("references/3.md", "3"),
            ("references/4.md", "4"),
            ("references/5.md", "5"),
        ],
    );
    let store = open_store(&app_data);
    for id in ["one", "two", "three", "four", "reader", "huge", "refs"] {
        gate_skill(&app_data, &store, id);
    }
    (dir, app_data, store)
}
#[test]
fn activation_budgets_cap_one_body_per_turn_three_active_and_32k() {
    let (_dir, app_data, store) = budget_fixture("skills-budget-activate");
    let mut session = SkillSession::new();
    session
        .activate(&app_data, &store, None, "one")
        .expect("one");
    let same_turn = session
        .activate(&app_data, &store, None, "two")
        .expect_err("one body per turn");
    assert!(same_turn.contains("skill_budget_exceeded"), "{same_turn}");
    for id in ["two", "three"] {
        session.next_turn();
        session.activate(&app_data, &store, None, id).expect(id);
    }
    session.next_turn();
    let too_many = session
        .activate(&app_data, &store, None, "four")
        .expect_err("three active max");
    assert!(too_many.contains("skill_budget_exceeded"), "{too_many}");
    let too_big = SkillSession::new()
        .activate(&app_data, &store, None, "huge")
        .expect_err("instruction cap");
    assert!(too_big.contains("skill_budget_exceeded"), "{too_big}");
}
#[test]
fn reference_reads_truncate_explicitly_and_enforce_run_and_turn_budgets() {
    let (_dir, app_data, store) = budget_fixture("skills-budget-reads");
    let mut reader = SkillSession::new();
    reader
        .activate(&app_data, &store, None, "reader")
        .expect("reader");
    let first = reader
        .read_reference(&app_data, &store, None, "reader", "references/a.md")
        .expect("first read");
    assert!(first.truncated);
    assert_eq!(first.bytes, 32 * 1024);
    assert!(first.text.contains("truncated: kept=32768"));
    reader.next_turn();
    let second = reader
        .read_reference(&app_data, &store, None, "reader", "references/b.md")
        .expect("second read");
    assert!(second.truncated);
    reader.next_turn();
    let over_run = reader
        .read_reference(&app_data, &store, None, "reader", "references/c.md")
        .expect_err("run budget");
    assert!(over_run.contains("skill_budget_exceeded"), "{over_run}");
    let mut turns = SkillSession::new();
    turns
        .activate(&app_data, &store, None, "refs")
        .expect("refs");
    for index in 1..=4 {
        turns
            .read_reference(
                &app_data,
                &store,
                None,
                "refs",
                &format!("references/{index}.md"),
            )
            .expect("within per-turn budget");
    }
    let fifth = turns
        .read_reference(&app_data, &store, None, "refs", "references/5.md")
        .expect_err("4 reads per turn");
    assert!(fifth.contains("skill_budget_exceeded"), "{fifth}");
}
#[test]
fn disable_enable_and_reload_keep_the_folder_and_catalog_state() {
    let (_dir, app_data, store) = budget_fixture("skills-enable");
    assert!(skills::set_enabled(&app_data, "one", false).expect("disable"));
    assert!(!skills::load_skill(&app_data, "one").expect("load").enabled);
    let disabled = SkillSession::new()
        .activate(&app_data, &store, None, "one")
        .expect_err("disabled");
    assert!(disabled.contains("skill_disabled"), "{disabled}");
    let catalog = skills::catalog_json(&app_data, &store)
        .expect("catalog")
        .to_string();
    assert!(catalog.contains("\"id\":\"one\"") && catalog.contains("\"enabled\":false"));
    assert!(skills::set_enabled(&app_data, "one", true).expect("enable"));
    let reloaded = skills::reload(&app_data, &store).expect("reload");
    assert_eq!(reloaded.get("reloaded").and_then(Json::as_bool), Some(true));
    assert!(reloaded.get("count").and_then(Json::as_u64).unwrap_or(0) >= 10);
    assert!(app_data.join("skills/one/SKILL.md").is_file());
}
