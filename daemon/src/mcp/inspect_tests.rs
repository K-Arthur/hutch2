use super::*;
use crate::json;
use crate::mcp::config_parse::parse_server;

fn config(text: &str) -> McpServerConfig {
    parse_server(&json::parse(text).expect("json")).expect("config")
}

fn local(command: &str, args: &str) -> McpServerConfig {
    config(&format!(
        r#"{{"schema_version":"1.0.0","name":"demo","transport":"stdio",
            "command":"{command}","args":{args}}}"#
    ))
}

fn temp_app_data(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hutch-inspect-{tag}-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[test]
fn local_preview_shows_the_exact_program_and_refuses_secrets_in_args() {
    let app_data = temp_app_data("local");
    let shell = resolve_program("sh", None).expect("sh on PATH");
    let preview = inspect(&app_data, &local("sh", r#"["-c","true","--token","abc"]"#));
    let text = preview.json.to_string();
    assert!(text.contains(&format!("\"program\":\"{}\"", shell.display())));
    assert!(text.contains("\"program_sha256\":\""));
    assert!(text.contains("\"args\":[\"-c\",\"true\",\"--token\",\"abc\"]"));
    assert_eq!(
        preview.refusals,
        vec!["credential_in_argument:3".to_string()]
    );
    assert!(text.contains(&format!("\"consent_digest\":\"{}\"", preview.digest)));
}

#[test]
fn the_digest_changes_when_anything_shown_changes() {
    let app_data = temp_app_data("digest");
    let first = inspect(&app_data, &local("sh", r#"["-c","true"]"#)).digest;
    let again = inspect(&app_data, &local("sh", r#"["-c","true"]"#)).digest;
    let other = inspect(&app_data, &local("sh", r#"["-c","false"]"#)).digest;
    assert_eq!(first, again);
    assert_ne!(first, other);
}

#[test]
fn a_missing_program_is_refused() {
    let app_data = temp_app_data("missing");
    let preview = inspect(&app_data, &local("hutch-no-such-program-xyz", "[]"));
    assert_eq!(preview.refusals, vec!["program_not_found".to_string()]);
}

#[test]
fn launchers_report_whether_the_package_version_is_pinned() {
    let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        launcher_note("npx", &args(&["-y", "@scope/server@1.4.2"])).as_deref(),
        Some("package_download:@scope/server@1.4.2")
    );
    assert_eq!(
        launcher_note("/usr/bin/npx", &args(&["-y", "@scope/server@latest"])).as_deref(),
        Some("unpinned_package:@scope/server@latest")
    );
    assert_eq!(
        launcher_note("uvx", &args(&["mcp-server-fetch"])).as_deref(),
        Some("unpinned_package:mcp-server-fetch")
    );
    assert_eq!(
        launcher_note("uvx", &args(&["mcp-server-fetch==2025.1.0"])).as_deref(),
        Some("package_download:mcp-server-fetch==2025.1.0")
    );
    assert_eq!(launcher_note("python3", &args(&["server.py"])), None);
}

#[test]
fn remote_preview_refuses_credentials_in_the_url_and_unsafe_addresses() {
    let app_data = temp_app_data("remote");
    let remote = |url: &str| {
        config(&format!(
            r#"{{"schema_version":"1.0.0","name":"far","transport":"streamable_http",
                "url":"{url}","allow_remote":true}}"#
        ))
    };
    let leaked = inspect(&app_data, &remote("https://93.184.216.34/mcp?api_key=abc"));
    assert!(leaked.refusals.contains(&"credential_in_url".to_string()));
    let metadata = inspect(&app_data, &remote("https://169.254.169.254/mcp"));
    assert!(metadata.refusals[0].starts_with("address_refused:"));
    let fine = inspect(&app_data, &remote("https://93.184.216.34/mcp"));
    assert!(fine.refusals.is_empty(), "{:?}", fine.refusals);
    assert!(
        fine.json
            .to_string()
            .contains("\"origin\":\"https://93.184.216.34:443\"")
    );
}
