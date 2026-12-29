use std::fs;
use std::path::Path;

use crate::supervisor::logs::LogFile;

/// Writes ZeroClaw's config when its content changed and returns whether it
/// did, with the agent ids the config renders (each needs a proxy token).
pub(crate) fn ensure_config_dir(
    config_dir: &Path,
    app_data: &Path,
    proxy_base: &str,
    bridge: Option<&Path>,
    log: &LogFile,
) -> std::io::Result<(bool, Vec<String>, String)> {
    fs::create_dir_all(config_dir)?;
    let config_path = config_dir.join("config.toml");
    let rendered = match crate::provider::zeroclaw::render_for_engine(app_data, proxy_base, bridge)
    {
        Ok(rendered) => rendered,
        Err(error) => {
            return Err(std::io::Error::other(format!(
                "provider configuration cannot render the ZeroClaw proxy config: {error}"
            )));
        }
    };
    if fs::read_to_string(&config_path).is_ok_and(|existing| existing == rendered.text) {
        return Ok((false, rendered.agents, rendered.text));
    }
    crate::supervisor::paths::write_atomic(&config_path, &rendered.text)?;
    log.note(&format!(
        "wrote ZeroClaw config for {} agent(s) through the provider proxy at {proxy_base}",
        rendered.agents.len()
    ));
    Ok((true, rendered.agents, rendered.text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_is_rewritten_only_when_its_content_changes() {
        let root = std::env::temp_dir().join(format!(
            "hutch-config-{}-{}",
            std::process::id(),
            crate::time::unix_millis()
        ));
        let config_dir = root.join("zeroclaw");
        let app_data = root.join("app-data");
        let log = LogFile::open(&root.join("test.log")).expect("log");
        let proxy = "http://127.0.0.1:1234/v1";
        let (wrote, agents, text) =
            ensure_config_dir(&config_dir, &app_data, proxy, None, &log).expect("first write");
        assert!(wrote);
        assert_eq!(agents, vec!["default".to_string()]);
        assert!(text.contains(proxy));
        assert!(
            !ensure_config_dir(&config_dir, &app_data, proxy, None, &log)
                .expect("unchanged")
                .0
        );
        let path = config_dir.join("config.toml");
        std::fs::write(&path, "stale").expect("stale config");
        assert!(
            ensure_config_dir(&config_dir, &app_data, proxy, None, &log)
                .expect("changed content")
                .0
        );
        let text = std::fs::read_to_string(&path).expect("config");
        assert!(text.contains(proxy));
        let _ = std::fs::remove_dir_all(&root);
    }
}
