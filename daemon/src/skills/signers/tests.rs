use super::*;
use std::process::Command;

fn base(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hutch-signers-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGF0ZXN0a2V5b25seWZvcnBhcnNpbmdvbmx5MDA= kevin@laptop";

#[test]
fn signers_are_kept_as_public_keys_only() {
    let app = base("add");
    let list = add(&app, "kevin", KEY).unwrap();
    assert_eq!(list.len(), 1);
    assert!(!list[0].public_key.contains("laptop"));
    let text = std::fs::read_to_string(path(&app)).unwrap();
    assert!(
        text.starts_with("kevin namespaces=\"git\" ssh-ed25519 AAAA"),
        "{text}"
    );
    assert!(add(&app, "kevin", "-----BEGIN OPENSSH PRIVATE KEY-----").is_err());
    assert!(add(&app, "bad name", KEY).is_err());
    assert!(add(&app, "kevin", "ssh-rsa AAAAB3Nza").is_err());
    assert!(remove(&app, "kevin").unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&app);
}

fn git(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(["-c", "gpg.format=ssh", "-c", "gpg.ssh.program=ssh-keygen"])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git")
}

#[test]
fn a_commit_signed_by_a_trusted_key_is_signed_and_others_are_not() {
    let root = base("verify");
    let key = root.join("key");
    let made = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "test", "-f"])
        .arg(&key)
        .status();
    if !made.is_ok_and(|status| status.success()) {
        eprintln!("ssh-keygen is not installed; only the unverified path is checked");
    }
    let repo = root.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    let signing = format!("user.signingkey={}", key.display());
    git(
        &repo,
        &[
            "-c",
            &signing,
            "commit",
            "-q",
            "--allow-empty",
            "-S",
            "-m",
            "signed",
        ],
    );
    let head = String::from_utf8_lossy(&git(&repo, &["rev-parse", "HEAD"]).stdout)
        .trim()
        .to_string();
    let fetched = Fetched::local(&repo.join(".git"), &head);
    let app = root.join("app");
    assert_eq!(verify(&app, &fetched), None, "no signers means unverified");
    let Ok(public) = std::fs::read_to_string(key.with_extension("pub")) else {
        let _ = std::fs::remove_dir_all(&root);
        return;
    };
    add(&app, "someone-else", KEY).unwrap();
    assert_eq!(
        verify(&app, &fetched),
        None,
        "an untrusted key is unverified"
    );
    add(&app, "kevin", &public).unwrap();
    assert_eq!(verify(&app, &fetched), Some("kevin".to_string()));
    let mut view = Json::object(vec![("trust", Json::string("unverified"))]);
    mark(&mut view, Some("kevin"));
    assert_eq!(view.get("trust").and_then(Json::as_str), Some("signed"));
    assert_eq!(view.get("signed_by").and_then(Json::as_str), Some("kevin"));
    let _ = std::fs::remove_dir_all(&root);
}
