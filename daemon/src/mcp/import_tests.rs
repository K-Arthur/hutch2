use super::*;
use crate::json;
use crate::provider::credentials::SystemCredentials;

fn dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("hutch-import-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const DESKTOP: &str = r#"{"mcpServers":{
    "github":{"command":"npx","args":["-y","@modelcontextprotocol/server-github@1.0.0"],
              "env":{"GITHUB_PERSONAL_ACCESS_TOKEN":"ghp_abcdefghijklmnopqrstu","PATH":"/usr/bin",
                     "LOG_LEVEL":"info"},"autoApprove":["search"]},
    "docs":{"url":"https://93.184.216.34/mcp","headers":{"Authorization":"Bearer xyz"}}
}}"#;

#[test]
fn credentials_move_to_the_store_and_configs_keep_references() {
    let app = dir("plan");
    let plan = plan(&app, &json::parse(DESKTOP).unwrap());
    assert!(plan.errors.is_empty(), "{:?}", plan.errors);
    let github = plan.entries.iter().find(|e| e.name == "github").unwrap();
    let text = github.config.to_string();
    assert!(!text.contains("ghp_"), "{text}");
    assert!(text.contains("\"GITHUB_PERSONAL_ACCESS_TOKEN\":\"keychain:hutch/mcp/github.GITHUB_PERSONAL_ACCESS_TOKEN\""));
    assert!(text.contains("\"PATH\":\"/usr/bin\"") && text.contains("\"LOG_LEVEL\":\"info\""));
    assert!(text.contains("\"allowlist\":[]"));
    assert!(github.notes[0].starts_with("autoApprove was not imported"));
    let docs = plan.entries.iter().find(|e| e.name == "docs").unwrap();
    assert!(
        docs.config
            .to_string()
            .contains("\"transport\":\"streamable_http\"")
    );
    assert!(docs.config.to_string().contains("\"allow_remote\":true"));
    assert_eq!(docs.secrets[0].1, "Bearer xyz");
    assert!(!plan_json(&plan).to_string().contains("Bearer xyz"));
}

#[test]
fn one_bad_entry_means_nothing_is_written() {
    let app = dir("bad");
    let credentials = SystemCredentials::file_store(&app);
    let doc = json::parse(
        r#"{"mcpServers":{"ok":{"command":"sh"},
            "bad name":{"command":"sh"},
            "leaky":{"command":"sh","args":["--token","abc"]},
            "input":{"command":"sh","env":{"K":"${input:key}"}}}}"#,
    )
    .unwrap();
    let plan = plan(&app, &doc);
    assert_eq!(
        plan.errors.len(),
        3,
        "{:?}",
        plan.errors.iter().map(|e| &e.1).collect::<Vec<_>>()
    );
    assert!(commit(&app, &credentials, &plan).is_err());
    assert!(!server_path(&app, "ok").exists());
}

#[test]
fn a_committed_import_needs_review_before_it_runs() {
    let app = dir("commit");
    let credentials = SystemCredentials::file_store(&app);
    let plan = plan(&app, &json::parse(DESKTOP).unwrap());
    commit(&app, &credentials, &plan).unwrap();
    assert!(server_path(&app, "github").exists());
    assert!(
        lifecycle::start_allowed(&app, "github")
            .unwrap_err()
            .contains("needs review")
    );
    let stored = credentials
        .mcp_credential_resolve("keychain:hutch/mcp/docs.Authorization")
        .unwrap();
    assert_eq!(stored, "Bearer xyz");
    let again = super::plan(&app, &json::parse(DESKTOP).unwrap());
    assert_eq!(again.errors.len(), 2, "names now taken");
}
