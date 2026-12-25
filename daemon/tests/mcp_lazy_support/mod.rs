use std::path::{Path, PathBuf};

pub const SECRET: &str = "mcp-media-secret-42";
pub const SECRET_REF: &str = "keychain:hutch/mcp/media.token";
pub fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mcp_media_server.py")
}
pub fn server_config(log: &Path) -> String {
    format!(
        r#"{{
          "schema_version":"1.0.0",
          "name":"media",
          "transport":"stdio",
          "command":"python3",
          "args":["{}"],
          "env":{{"FIXTURE_LOG":"{}"}},
          "env_refs":{{"MEDIA_SECRET":"{SECRET_REF}"}},
          "allowlist":["snapshot","audio_clip","resource_blob","leak","publish_reel"],
          "tool_classes":{{
            "snapshot":"read","audio_clip":"read","resource_blob":"read",
            "leak":"read","publish_reel":"send"
          }},
          "tool_tiers":{{
            "snapshot":"auto_allow_read","audio_clip":"auto_allow_read",
            "resource_blob":"auto_allow_read","leak":"auto_allow_read",
            "publish_reel":"require_approval_external_publish"
          }},
          "prices":{{"publish_reel":0.0}},
          "idle_timeout_s":0.15,
          "connect_timeout_s":5.0,
          "tool_timeout_s":5.0,
          "max_output_bytes":1048576
        }}"#,
        fixture().display(),
        log.display()
    )
}
