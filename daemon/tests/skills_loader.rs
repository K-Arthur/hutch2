#[path = "support/mod.rs"]
mod support;
use hutch_daemon::skills;
use support::TestDir;
fn simple_md(id: &str, body: &str) -> String {
    format!(
        "---\nname: {id}\ndescription: {id} helper\nallowed-tools: studio_platforms\n---\n\n{body}\n"
    )
}
#[test]
fn loader_enforces_caps_symlinks_and_malformed_frontmatter() {
    let dir = TestDir::new("skills-caps");
    let app_data = dir.app_data();
    let root = app_data.join("skills");
    let many = root.join("many");
    std::fs::create_dir_all(&many).expect("many dir");
    std::fs::write(many.join("SKILL.md"), simple_md("many", "body")).expect("md");
    for index in 0..64 {
        std::fs::write(many.join(format!("f{index}.txt")), "x").expect("file");
    }
    let error = skills::load_skill(&app_data, "many").expect_err("file cap");
    assert!(error.contains("64 file limit"), "{error}");
    let big = root.join("big");
    std::fs::create_dir_all(&big).expect("big dir");
    std::fs::write(big.join("SKILL.md"), simple_md("big", "body")).expect("md");
    std::fs::write(big.join("blob.bin"), vec![0u8; 512 * 1024 + 1]).expect("big file");
    let error = skills::load_skill(&app_data, "big").expect_err("file byte cap");
    assert!(error.contains("byte limit"), "{error}");
    let total = root.join("total");
    std::fs::create_dir_all(&total).expect("total dir");
    std::fs::write(total.join("SKILL.md"), simple_md("total", "body")).expect("md");
    for index in 0..3 {
        std::fs::write(total.join(format!("b{index}.bin")), vec![1u8; 400 * 1024]).expect("chunk");
    }
    let error = skills::load_skill(&app_data, "total").expect_err("total cap");
    assert!(error.contains("total size limit"), "{error}");
    let malformed = root.join("broken");
    std::fs::create_dir_all(&malformed).expect("broken dir");
    std::fs::write(malformed.join("SKILL.md"), "---\nname: broken\nno close").expect("md");
    let error = skills::load_skill(&app_data, "broken").expect_err("unclosed frontmatter");
    assert!(error.contains("closing ---"), "{error}");
    let git = root.join("gitdir");
    std::fs::create_dir_all(git.join(".git")).expect("git dir");
    std::fs::write(git.join("SKILL.md"), simple_md("gitdir", "body")).expect("md");
    std::fs::write(git.join(".git/config"), "x").expect("git file");
    let error = skills::load_skill(&app_data, "gitdir").expect_err(".git refused");
    assert!(error.contains(".git"), "{error}");
    #[cfg(unix)]
    {
        let linked = root.join("linked");
        std::fs::create_dir_all(&linked).expect("linked dir");
        std::fs::write(linked.join("SKILL.md"), simple_md("linked", "body")).expect("md");
        std::os::unix::fs::symlink("/etc/hostname", linked.join("escape")).expect("symlink");
        let error = skills::load_skill(&app_data, "linked").expect_err("symlink refused");
        assert!(error.contains("symlink"), "{error}");
    }
}
#[test]
fn shipped_skill_declared_tools_exist_and_approval_tools_are_absent() {
    let catalog = hutch_daemon::agent_bridge::catalog();
    let names: Vec<&str> = catalog.iter().map(|tool| tool.name.as_str()).collect();
    for builtin in skills::builtin::all() {
        let (frontmatter, _) = skills::frontmatter::parse_skill_md(builtin.text).expect("parse");
        for tool in &frontmatter.allowed_tools {
            assert!(
                names.contains(&tool.as_str()),
                "{} declares missing tool {tool}",
                builtin.id
            );
            for forbidden in [
                "studio_item_publish",
                "studio_item_submit",
                "studio_item_schedule",
                "studio_item_approve",
                "edit_plan_approve",
            ] {
                assert_ne!(tool, forbidden, "{} declares {forbidden}", builtin.id);
            }
        }
        for reference in builtin.references {
            assert!(skills::validate_draft_path(reference.path).is_ok());
        }
    }
}
