use super::*;

#[test]
fn status_parser_strips_nested_workspace_prefix_and_reads_branch() {
    let raw = "## code/fix...origin/code/fix [ahead 2, behind 1]\0 M clients/web/a.js\0?? clients/web/new file.txt\0 D README.md\0";
    let summary = parse_status(raw, "clients/");
    assert_eq!(summary.branch.as_deref(), Some("code/fix"));
    assert_eq!(summary.ahead, 2);
    assert_eq!(summary.behind, 1);
    let paths: Vec<&str> = summary
        .files
        .iter()
        .map(|file| file.path.as_str())
        .collect();
    assert!(paths.contains(&"web/a.js"));
    assert!(paths.contains(&"web/new file.txt"));
    assert!(!paths.contains(&"README.md"));
    assert_eq!(summary.files[0].change, "modified");
    assert_eq!(summary.files[1].change, "untracked");
}

#[test]
fn change_classification_covers_rename_conflict_and_delete() {
    assert_eq!(classify("R "), "renamed");
    assert_eq!(classify("UU"), "conflicted");
    assert_eq!(classify(" D"), "deleted");
    assert_eq!(classify("A "), "added");
    assert_eq!(classify("??"), "untracked");
}

#[test]
fn branch_validation_refuses_flags_dotdot_and_brace_at() {
    assert!(super::super::git_write::validate_branch("code/fix-1.2").is_ok());
    for bad in ["-x", "a..b", "a@{b", "a b", "", "a\\b"] {
        assert!(
            super::super::git_write::validate_branch(bad).is_err(),
            "{bad}"
        );
    }
}

#[test]
#[cfg(unix)]
fn git_commit_does_not_run_repository_hooks() {
    use std::os::unix::fs::PermissionsExt;
    let repo = std::env::temp_dir().join(format!(
        "hutch-code-git-hook-{}-{}",
        std::process::id(),
        crate::time::unix_millis()
    ));
    std::fs::create_dir_all(&repo).expect("repo");
    let run = |args: &[&str]| {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(&repo)
            .output()
            .expect("git");
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    run(&["init", "-q"]);
    run(&["config", "user.email", "test@example.invalid"]);
    run(&["config", "user.name", "Hutch Test"]);
    std::fs::write(repo.join("seed.txt"), "seed\n").expect("seed");
    run(&["add", "seed.txt"]);
    run(&["commit", "-q", "-m", "seed"]);
    let hook = repo.join(".git/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\ntouch hook-ran\nexit 1\n").expect("hook");
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).expect("mode");
    std::fs::write(repo.join("next.txt"), "next\n").expect("next");
    let paths = vec!["next.txt".to_string()];
    super::super::git_write::commit(&repo, "safe commit", Some(&paths)).expect("commit");
    assert!(!repo.join("hook-ran").exists(), "repository hook executed");
    let _ = std::fs::remove_dir_all(&repo);
}
