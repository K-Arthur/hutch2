use std::fs::{self, OpenOptions};

use super::Fixture;

use crate::preview::paths::{
    MAX_FILE_BYTES, PathError, decode_relative, encode_relative_path, percent_decode_once,
    resolve_entry, resolve_path,
};

fn segments(raw: &str) -> Result<Vec<String>, PathError> {
    decode_relative(raw)
}

#[test]
fn percent_decoding_runs_once_and_rejects_malformed_escapes() {
    assert_eq!(percent_decode_once("a%20b%2Fc").expect("decode"), "a b/c");
    assert_eq!(percent_decode_once("100%25").expect("decode"), "100%");
    assert!(percent_decode_once("%").is_err());
    assert!(percent_decode_once("%2").is_err());
    assert!(percent_decode_once("%GG").is_err());
    assert!(percent_decode_once("%ff").is_err());
    assert!(decode_relative("%00").is_err());
}

#[test]
fn traversal_dotfiles_backslashes_drives_and_unc_are_rejected() {
    for raw in [
        "../outside.html",
        "%2e%2e/outside.html",
        "%2E%2E/outside.html",
        "..%2foutside.html",
        "sub/../outside.html",
        "..%5coutside.html",
        "..\\outside.html",
        "%5c%5cserver%5cshare%5cfile.html",
        "%2fetc/passwd",
        "/etc/passwd",
        "C:%5coutside.html",
        "C:/outside.html",
        "a%00b.html",
        "./index.html",
        ".env",
        ".git/config",
        "folder/.hidden/page.html",
        "folder//page.html",
        "CON",
        "nul.txt",
        "com1.html",
        "trailing./page.html",
    ] {
        assert!(
            segments(raw).is_err(),
            "accepted traversal-like path {raw:?}"
        );
    }
    assert!(segments("").expect("root").is_empty());
    assert_eq!(segments("sub/").expect("dir"), vec!["sub"]);
}

#[test]
fn double_encoded_traversal_stays_a_literal_missing_name() {
    let fixture = Fixture::new("double");
    let parsed = segments("%252e%252e%252foutside.html").expect("single pass only");
    assert_eq!(parsed, vec!["%2e%2e%2foutside.html"]);
    let result = resolve_path(&fixture.workspace, None, &parsed);
    assert!(matches!(result, Err(PathError::NotFound)));
}

#[test]
fn encoding_roundtrip_preserves_spaces_unicode_and_reserved_chars() {
    let fixture = Fixture::new("encode");
    let name = "my page #1?.html";
    let path = fixture.write(name, "<h1>encoded</h1>");
    assert!(path.is_file());
    let relative = "dir café/my page #1?.html";
    let fixture2 = Fixture::new("encode2");
    fixture2.write(relative, "<h1>encoded</h1>");
    let encoded = encode_relative_path(relative);
    assert_eq!(encoded, "dir%20caf%C3%A9/my%20page%20%231%3F.html");
    let parsed = decode_relative(&encoded).expect("decode encoded");
    let resolved = resolve_path(&fixture2.workspace, None, &parsed).expect("resolve");
    assert_eq!(resolved.relative, relative);
}

#[test]
fn directory_requests_only_serve_index_html_and_never_list() {
    let fixture = Fixture::new("dirs");
    fixture.write("index.html", "<h1>root</h1>");
    fixture.write("sub/index.html", "<h1>sub</h1>");
    fixture.write("empty/other.html", "<h1>other</h1>");
    let root = resolve_path(&fixture.workspace, None, &[]).expect("root index");
    assert_eq!(root.relative, "index.html");
    let sub = resolve_path(&fixture.workspace, None, &segments("sub").unwrap()).expect("sub");
    assert_eq!(sub.relative, "sub/index.html");
    let empty = resolve_path(&fixture.workspace, None, &segments("empty").unwrap());
    assert!(matches!(empty, Err(PathError::NotFound)));
}

#[test]
fn missing_hidden_and_oversized_files_are_refused() {
    let fixture = Fixture::new("caps");
    fixture.write(".hidden.html", "<h1>hidden</h1>");
    let hidden = fixture.workspace.join(".hidden.html");
    assert!(matches!(
        resolve_entry(&fixture.workspace, None, &hidden),
        Err(PathError::Forbidden)
    ));
    assert!(matches!(
        resolve_path(&fixture.workspace, None, &segments("missing.html").unwrap()),
        Err(PathError::NotFound)
    ));
    let large = fixture.workspace.join("large.html");
    let file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&large)
        .expect("large file");
    file.set_len(MAX_FILE_BYTES + 1).expect("sparse size");
    assert!(matches!(
        resolve_path(&fixture.workspace, None, &segments("large.html").unwrap()),
        Err(PathError::TooLarge)
    ));
}

#[test]
fn app_data_nested_in_workspace_is_not_served() {
    let fixture = Fixture::new("appdata");
    let inside = fixture.app_data.join("secret.html");
    fs::create_dir_all(&fixture.app_data).expect("app data");
    fs::write(&inside, "SECRET").expect("secret");
    let absolute = fixture.workspace.join("app.html");
    fs::write(&absolute, "SECRET").expect("absolute");
    #[cfg(unix)]
    {
        let nested = fixture.workspace.join("app-data-link");
        std::os::unix::fs::symlink(&fixture.app_data, &nested).expect("symlink app data");
        let result = resolve_path(
            &fixture.workspace,
            Some(&fixture.app_data),
            &segments("app-data-link/secret.html").unwrap(),
        );
        assert!(matches!(result, Err(PathError::Forbidden)));
    }
    let clean = resolve_entry(&fixture.workspace, Some(&fixture.app_data), &absolute);
    assert!(clean.is_ok());
}

#[test]
fn workspace_nested_under_app_data_still_serves_its_own_files() {
    let fixture = Fixture::new("nested-workspace");
    let workspace = fixture.app_data.join("workspace");
    fs::create_dir_all(&workspace).expect("nested workspace");
    fs::write(workspace.join("index.html"), "<h1>nested</h1>").expect("nested page");
    let resolved = resolve_path(
        &workspace,
        Some(&fixture.app_data),
        &segments("index.html").unwrap(),
    )
    .expect("nested workspace page");
    assert_eq!(resolved.relative, "index.html");
}

#[cfg(unix)]
#[test]
fn symlink_escape_is_rejected_while_internal_symlink_resolves_inside() {
    let fixture = Fixture::new("symlink");
    let outside = fixture.root.join("outside.html");
    fs::write(&outside, "SECRET_OUTSIDE").expect("outside");
    let escape = fixture.workspace.join("escape.html");
    std::os::unix::fs::symlink(&outside, &escape).expect("escape symlink");
    assert!(matches!(
        resolve_entry(&fixture.workspace, None, &escape),
        Err(PathError::Forbidden)
    ));
    assert!(matches!(
        resolve_path(&fixture.workspace, None, &segments("escape.html").unwrap()),
        Err(PathError::Forbidden)
    ));
    fixture.write("target.html", "<h1>inside</h1>");
    let alias = fixture.workspace.join("alias.html");
    std::os::unix::fs::symlink(fixture.workspace.join("target.html"), &alias)
        .expect("internal symlink");
    let resolved = resolve_path(&fixture.workspace, None, &segments("alias.html").unwrap())
        .expect("internal symlink");
    assert_eq!(resolved.relative, "target.html");
}
