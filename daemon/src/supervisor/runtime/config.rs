use std::fs;
use std::path::Path;

use crate::supervisor::logs::LogFile;

pub(crate) fn ensure_config_dir(
    config_dir: &Path,
    app_data: &Path,
    proxy_base: &str,
    log: &LogFile,
) -> std::io::Result<()> {
    fs::create_dir_all(config_dir)?;
    let config_path = config_dir.join("config.toml");
    let rendered = match crate::provider::zeroclaw::render(app_data, proxy_base) {
        Ok(Some(rendered)) => rendered,
        Ok(None) => crate::provider::zeroclaw::render_seed(proxy_base),
        Err(error) => {
            return Err(std::io::Error::other(format!(
                "provider configuration cannot render the ZeroClaw proxy config: {error}"
            )));
        }
    };
    crate::supervisor::paths::write_atomic(&config_path, &rendered.text)?;
    log.note(&format!(
        "wrote ZeroClaw config through the provider proxy at {proxy_base}"
    ));
    Ok(())
}
