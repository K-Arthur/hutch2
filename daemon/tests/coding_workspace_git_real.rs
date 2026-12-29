//! Real coding workspace Git, checks and worktree proof (ignored; run manually).
//!
//! Starts the real daemon Channel with a temporary Git repository, creates a
//! real engine ACP session (installed OpenCode or Command Code binary), runs
//! `.hutch/checks.json` through PolicyGate approval, commits a real file
//! through PolicyGate approval, and creates a real `git worktree`. No fake ACP
//! server or fixture is used.

#[path = "support/mod.rs"]
mod base_support;

use std::path::{Path, PathBuf};
use std::time::Duration;

use base_support::coding_real::{
    add_and_trust, create_session, get_json, open_channel, request, run_state, wait_run,
    write_policy,
};
use hutch_daemon::json::{self, Json};

#[test]
#[ignore = "real OpenCode/Command Code binary and git: run manually"]
fn real_coding_workspace_checks_commit_worktree() {
    let engine =
        std::env::var("HUTCH_CODING_REAL_ENGINE").unwrap_or_else(|_| "opencode".to_string());
    let auth_mode =
        std::env::var("HUTCH_CODING_REAL_AUTH").unwrap_or_else(|_| "external".to_string());
    let dir = base_support::TestDir::new("coding-git-real");
    let repo = dir.path().join("repo");
    init_repo(&repo);
    let app_data = dir.app_data();
    std::fs::create_dir_all(&app_data).expect("app data");
    write_policy(&app_data, &repo);
    let (channel, port) = open_channel(app_data.clone());
    let workspace = add_and_trust(port, &repo);
    let workspace_id = workspace
        .get("id")
        .and_then(Json::as_str)
        .expect("workspace id")
        .to_string();
    let session = create_session(port, &workspace_id, &engine, &auth_mode);
    let session_id = session
        .get("session_id")
        .and_then(Json::as_str)
        .expect("session id")
        .to_string();
    let checks = prove_checks(port, &repo, &session_id);
    let commit = prove_commit(port, &repo, &workspace_id);
    let worktree = prove_worktree(port, &repo, &workspace_id, &commit);
    println!(
        "REAL_CODING_GIT_PROOF engine={engine} auth={auth_mode} session={session_id} checks={checks} commit={commit} worktree={worktree}"
    );
    channel.shutdown();
    channel.wait();
}

fn init_repo(repo: &Path) {
    std::fs::create_dir_all(repo).expect("repo dir");
    git(repo, &["init", "-q", "-b", "main"]);
    git(
        repo,
        &["config", "user.email", "hutch-real@example.invalid"],
    );
    git(repo, &["config", "user.name", "Hutch Real Test"]);
    git(repo, &["config", "commit.gpgsign", "false"]);
    std::fs::write(repo.join("README.md"), "hutch coding real repo\n").expect("seed file");
    git(repo, &["add", "README.md"]);
    git(repo, &["commit", "-q", "-m", "Initial commit"]);
}

fn git(repo: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn prove_checks(port: u16, repo: &Path, session_id: &str) -> String {
    let dir = repo.join(".hutch");
    std::fs::create_dir_all(&dir).expect(".hutch dir");
    let config = Json::object(vec![(
        "test",
        Json::Array(vec![Json::Array(vec![
            Json::string("touch"),
            Json::string("checks-touched.txt"),
        ])]),
    )]);
    std::fs::write(dir.join("checks.json"), config.to_string()).expect("checks config");
    let path = format!("/v1/coding/sessions/{session_id}/checks");
    let (status, text) = request(port, "POST", &path, Some(&Json::object(vec![])));
    assert_eq!(status, 202, "start checks: {text}");
    let started = json::parse(&text).expect("checks start");
    let run_id = started
        .get("run")
        .and_then(|run| run.get("id"))
        .and_then(Json::as_str)
        .expect("check run id")
        .to_string();
    let detail = wait_run(port, &run_id, Duration::from_secs(120));
    assert_eq!(run_state(&detail), "completed", "checks run: {detail}");
    assert_checks_artifact(&detail, port, session_id);
    assert!(
        repo.join("checks-touched.txt").is_file(),
        "check command did not run"
    );
    let _ = std::fs::remove_file(repo.join("checks-touched.txt"));
    let _ = std::fs::remove_file(dir.join("checks.json"));
    let _ = std::fs::remove_dir(&dir);
    format!("passed:{run_id}")
}

fn assert_checks_artifact(detail: &Json, port: u16, session_id: &str) {
    let artifact = unmapped_artifact(detail, "coding_checks");
    assert_eq!(
        artifact.get("passed").and_then(Json::as_bool),
        Some(true),
        "checks artifact: {artifact}"
    );
    let results = artifact
        .get("results")
        .and_then(Json::as_array)
        .expect("check results");
    let first = results.first().expect("check result");
    assert_eq!(
        first.get("passed").and_then(Json::as_bool),
        Some(true),
        "check result: {first}"
    );
    let command = first
        .get("command")
        .and_then(Json::as_array)
        .map(|parts| parts.iter().filter_map(Json::as_str).collect::<Vec<_>>())
        .unwrap_or_default();
    assert_eq!(command, vec!["touch", "checks-touched.txt"]);
    let latest = get_json(port, &format!("/v1/coding/sessions/{session_id}/checks"));
    assert_eq!(
        latest
            .get("checks")
            .and_then(|c| c.get("passed"))
            .and_then(Json::as_bool),
        Some(true)
    );
}

fn prove_commit(port: u16, repo: &Path, workspace_id: &str) -> String {
    std::fs::write(repo.join("engine-note.txt"), "committed through hutch\n").expect("note");
    let body = Json::object(vec![
        ("message", Json::string("Add engine note")),
        ("files", Json::Array(vec![Json::string("engine-note.txt")])),
    ]);
    let path = format!("/v1/coding/workspaces/{workspace_id}/commit");
    let (status, text) = request(port, "POST", &path, Some(&body));
    assert_eq!(status, 202, "start commit: {text}");
    let run_id = json::parse(&text)
        .expect("commit run")
        .get("id")
        .and_then(Json::as_str)
        .expect("commit run id")
        .to_string();
    let detail = wait_run(port, &run_id, Duration::from_secs(120));
    assert_eq!(run_state(&detail), "completed", "commit run: {detail}");
    let artifact = unmapped_artifact(&detail, "coding_commit");
    assert_eq!(
        artifact.get("passed").and_then(Json::as_bool),
        Some(true),
        "commit artifact: {artifact}"
    );
    let sha = git(repo, &["rev-parse", "HEAD"]);
    assert_eq!(git(repo, &["log", "-1", "--pretty=%s"]), "Add engine note");
    let status_text = git(repo, &["status", "--porcelain"]);
    assert!(status_text.is_empty(), "tree after commit: {status_text}");
    sha
}

fn prove_worktree(port: u16, repo: &Path, workspace_id: &str, commit: &str) -> String {
    let branch = format!("code/real-check-{}", hutch_daemon::time::unix_millis());
    let body = Json::object(vec![
        ("branch", Json::string(&branch)),
        ("base", Json::string("HEAD")),
    ]);
    let path = format!("/v1/coding/workspaces/{workspace_id}/worktrees");
    let (status, text) = request(port, "POST", &path, Some(&body));
    assert_eq!(status, 201, "add worktree: {text}");
    let workspace = json::parse(&text).expect("worktree");
    let worktree = PathBuf::from(
        workspace
            .get("path")
            .and_then(Json::as_str)
            .expect("worktree path"),
    );
    assert!(worktree.is_dir(), "worktree directory missing");
    assert_eq!(
        std::fs::read_to_string(worktree.join("engine-note.txt")).expect("worktree file"),
        "committed through hutch\n"
    );
    assert_eq!(
        git(&worktree, &["rev-parse", "--abbrev-ref", "HEAD"]),
        branch
    );
    assert_eq!(git(&worktree, &["rev-parse", "HEAD"]), commit);
    assert_eq!(git(repo, &["rev-parse", "--abbrev-ref", "HEAD"]), "main");
    branch
}

fn unmapped_artifact<'a>(detail: &'a Json, kind: &str) -> &'a Json {
    detail
        .get("unmapped")
        .and_then(Json::as_array)
        .and_then(|items| {
            items
                .iter()
                .filter_map(|item| item.get("raw"))
                .find(|raw| raw.get("artifact_kind").and_then(Json::as_str) == Some(kind))
        })
        .unwrap_or_else(|| panic!("no {kind} artifact in {detail}"))
}
