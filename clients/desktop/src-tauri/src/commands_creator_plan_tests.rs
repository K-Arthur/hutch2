use std::fs;
use std::path::PathBuf;

use super::resolve_export_folder;

fn workspace(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("hutch-export-folder-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("exports/nle/launch-short")).expect("exports");
    fs::create_dir_all(dir.join("notes")).expect("notes");
    fs::write(dir.join("exports/readme.txt"), "x").expect("file");
    fs::canonicalize(&dir).expect("canonical")
}

#[test]
fn a_folder_inside_exports_resolves() {
    let ws = workspace("ok");
    let folder = resolve_export_folder(&ws, "exports/nle/launch-short").expect("resolves");
    assert_eq!(folder, ws.join("exports/nle/launch-short"));
}

#[test]
fn nothing_outside_the_exports_folder_opens() {
    let ws = workspace("refuse");
    for bad in [
        "notes",
        "../notes",
        "exports/../notes",
        "/etc",
        "exports/../../etc",
        "",
    ] {
        assert!(
            resolve_export_folder(&ws, bad).is_err(),
            "{bad:?} must be refused"
        );
    }
}

#[test]
fn a_file_or_a_missing_folder_is_not_a_folder_to_open() {
    let ws = workspace("kinds");
    assert!(resolve_export_folder(&ws, "exports/readme.txt").is_err());
    assert!(resolve_export_folder(&ws, "exports/nle/not-there").is_err());
}

#[cfg(unix)]
#[test]
fn a_link_out_of_exports_is_refused() {
    let ws = workspace("link");
    std::os::unix::fs::symlink(ws.join("notes"), ws.join("exports/nle/sneaky")).expect("symlink");
    assert!(resolve_export_folder(&ws, "exports/nle/sneaky").is_err());
}
