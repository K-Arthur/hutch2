use std::fs;
use std::path::Path;

use crate::supervisor::logs::LogFile;

pub(crate) fn ensure_config_dir(
    config_dir: &Path,
    app_data: &Path,
    proxy_base: &str,
    bridge: Option<&Path>,
    log: &LogFile,
) -> std::io::Result<bool> {
    fs::create_dir_all(config_dir)?;
    let config_path = config_dir.join("config.toml");
    let rendered = match crate::provider::zeroclaw::render_with(app_data, proxy_base, bridge) {
        Ok(Some(rendered)) => rendered,
        Ok(None) => crate::provider::zeroclaw::render_seed_with(proxy_base, bridge),
        Err(error) => {
            return Err(std::io::Error::other(format!(
                "provider configuration cannot render the ZeroClaw proxy config: {error}"
            )));
        }
    };
    if fs::read_to_string(&config_path).is_ok_and(|existing| existing == rendered.text) {
        return Ok(false);
    }
    crate::supervisor::paths::write_atomic(&config_path, &rendered.text)?;
    log.note(&format!(
        "wrote ZeroClaw config through the provider proxy at {proxy_base}"
    ));
    Ok(true)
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
        assert!(ensure_config_dir(&config_dir, &app_data, proxy, None, &log).expect("first write"));
        assert!(!ensure_config_dir(&config_dir, &app_data, proxy, None, &log).expect("unchanged"));
        let path = config_dir.join("config.toml");
        std::fs::write(&path, "stale").expect("stale config");
        assert!(
            ensure_config_dir(&config_dir, &app_data, proxy, None, &log).expect("changed content")
        );
        let text = std::fs::read_to_string(&path).expect("config");
        assert!(text.contains(proxy));
        let _ = std::fs::remove_dir_all(&root);
    }
}
