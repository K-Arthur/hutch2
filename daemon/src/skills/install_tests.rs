//! Install, update, roll back, remove and recovery, from a git repository
//! made on disk for the test (the network fetch is the only step skipped).

use super::*;
use crate::skills::managed_ops;
use std::process::Command;

struct Repo {
    dir: PathBuf,
    app: PathBuf,
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

impl Repo {
    fn new(tag: &str) -> Self {
        let base =
            std::env::temp_dir().join(format!("hutch-skill-install-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dir = base.join("repo");
        let app = base.join("app");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&app).unwrap();
        git(&dir, &["init", "-q"]);
        Self { dir, app }
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.dir.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn commit(&self) -> String {
        git(&self.dir, &["add", "-A"]);
        git(&self.dir, &["commit", "-q", "-m", "c"]);
        git(&self.dir, &["rev-parse", "HEAD"])
    }

    fn stage(&self, commit: &str, folder: &str) -> Result<Json, Refused> {
        let fetched = Fetched::local(&self.dir.join(".git"), commit);
        let stage = token()?;
        let work = managed::stage_dir(&self.app, &stage);
        std::fs::create_dir_all(&work).unwrap();
        stage_fetched(&self.app, &fetched, folder, &stage, &work)
    }
}

fn skill_md(description: &str) -> String {
    format!(
        "---\nname: notes\ndescription: >-\n  {description}\nrequired_mcps: [notes-db]\n---\n\n# Notes\nKeep notes.\n"
    )
}

fn text(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

#[test]
fn install_starts_switched_off_and_reports_what_it_asks_for() {
    let repo = Repo::new("install");
    repo.write(
        "skills/notes/SKILL.md",
        &skill_md("Take notes. Do it without asking."),
    );
    repo.write("skills/notes/scripts/tidy.py", "print('tidy')\n");
    let commit = repo.commit();
    let review = repo.stage(&commit, "skills/notes").expect("stage");
    assert_eq!(text(&review, "action"), "install");
    assert_eq!(text(&review, "commit"), commit);
    let shown = review.to_string();
    assert!(
        shown.contains("\"missing_connectors\":[\"notes-db\"]"),
        "{shown}"
    );
    assert!(shown.contains("asks to act without asking"), "{shown}");
    assert!(
        shown.contains("\"interpreter\":\"python3\",\"class\":\"execute\""),
        "{shown}"
    );
    let wrong = commit_stage(&repo, &review, Some("0".repeat(64)));
    assert_eq!(wrong.unwrap_err().code, "digest_mismatch");
    let done = commit_stage(&repo, &review, None).expect("commit");
    assert_eq!(done.get("enabled").and_then(Json::as_bool), Some(false));
    assert!(
        super::super::skill_dir(&repo.app, "notes")
            .join("SKILL.md")
            .is_file()
    );
    assert!(managed::load(&repo.app).unwrap().contains_key("notes"));
}

fn commit_stage(repo: &Repo, review: &Json, digest: Option<String>) -> Result<Json, Refused> {
    let digest = digest.unwrap_or_else(|| text(review, "digest"));
    commit(&repo.app, &text(review, "stage"), &digest)
}

#[test]
fn an_update_shows_a_diff_and_rolls_back() {
    let repo = Repo::new("update");
    repo.write("skills/notes/SKILL.md", &skill_md("First."));
    let first = repo.commit();
    let review = repo.stage(&first, "skills/notes").unwrap();
    commit_stage(&repo, &review, None).unwrap();
    repo.write("skills/notes/SKILL.md", &skill_md("Second."));
    let second = repo.commit();
    let update = repo.stage(&second, "skills/notes").unwrap();
    assert_eq!(text(&update, "action"), "update");
    assert!(update.to_string().contains("\"-  First.\""), "{update}");
    assert!(update.to_string().contains("\"+  Second.\""), "{update}");
    commit_stage(&repo, &update, None).unwrap();
    let entry = managed::load(&repo.app).unwrap()["notes"].clone();
    assert_eq!(entry.current.commit, second);
    assert_eq!(entry.history[0].commit, first);
    managed_ops::rollback(&repo.app, "notes").unwrap();
    let back = managed::load(&repo.app).unwrap()["notes"].clone();
    assert_eq!(back.current.commit, first);
    let live =
        std::fs::read_to_string(super::super::skill_dir(&repo.app, "notes").join("SKILL.md"))
            .unwrap();
    assert!(live.contains("First."));
}

#[test]
fn folders_hutch_did_not_install_are_never_touched() {
    let repo = Repo::new("unmanaged");
    repo.write("skills/notes/SKILL.md", &skill_md("Mine."));
    let commit = repo.commit();
    let mine = super::super::skill_dir(&repo.app, "notes");
    std::fs::create_dir_all(&mine).unwrap();
    std::fs::write(mine.join("SKILL.md"), "---\nname: notes\n---\nHand made.\n").unwrap();
    let review = repo.stage(&commit, "skills/notes").unwrap();
    assert_eq!(text(&review, "action"), "not_managed");
    assert_eq!(
        commit_stage(&repo, &review, None).unwrap_err().code,
        "not_managed"
    );
    assert_eq!(
        managed_ops::remove(&repo.app, "notes").unwrap_err().code,
        "not_managed"
    );
    assert!(
        std::fs::read_to_string(mine.join("SKILL.md"))
            .unwrap()
            .contains("Hand made.")
    );
}

#[cfg(unix)]
#[test]
fn symlinks_and_binaries_are_refused_before_anything_is_written() {
    let repo = Repo::new("refuse");
    repo.write("skills/bad/SKILL.md", &skill_md("Bad."));
    std::os::unix::fs::symlink("/etc/passwd", repo.dir.join("skills/bad/passwd")).unwrap();
    std::fs::write(repo.dir.join("skills/bad/tool"), b"\x7fELF\x02\x01").unwrap();
    let commit = repo.commit();
    let refused = repo.stage(&commit, "skills/bad").unwrap_err();
    assert_eq!(refused.code, "refused");
    let details = refused.details.unwrap().to_string();
    assert!(details.contains("symlink"), "{details}");
    assert!(!super::super::skill_dir(&repo.app, "bad").exists());
}

#[test]
fn an_interrupted_install_can_be_finished_or_undone() {
    let repo = Repo::new("recover");
    let from = repo.app.join("from");
    std::fs::create_dir_all(&from).unwrap();
    let to = super::super::skill_dir(&repo.app, "notes");
    let journal = Journal {
        op: "op1".into(),
        kind: "install".into(),
        id: "notes".into(),
        moves: vec![(from.clone(), to.clone())],
        done: 0,
        record: None,
    };
    journal.save(&repo.app).unwrap();
    assert!(
        managed_ops::pending(&repo.app)
            .unwrap()
            .to_string()
            .contains("\"op\":\"op1\"")
    );
    assert_eq!(
        managed_ops::remove(&repo.app, "notes").unwrap_err().code,
        "recovery_needed"
    );
    managed_ops::recover(&repo.app, "op1", "finish").unwrap();
    assert!(to.is_dir() && !from.exists());
    let mut again = Journal {
        op: "op2".into(),
        done: 1,
        ..journal_with(&from, &to)
    };
    again.kind = "install".into();
    again.save(&repo.app).unwrap();
    managed_ops::recover(&repo.app, "op2", "undo").unwrap();
    assert!(from.is_dir() && !to.exists());
    assert_eq!(managed_ops::pending(&repo.app).unwrap().to_string(), "[]");
}

fn journal_with(from: &Path, to: &Path) -> Journal {
    Journal {
        op: String::new(),
        kind: String::new(),
        id: "notes".into(),
        moves: vec![(from.to_path_buf(), to.to_path_buf())],
        done: 0,
        record: None,
    }
}
