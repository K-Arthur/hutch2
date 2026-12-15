use std::fs;
use std::path::{Path, PathBuf};

use crate::supervisor::logs::LogFile;

const DEFAULT_CONFIG: &str = "schema_version = 4

[tools]
optional = [\"*\"]

[providers.models.openrouter.default]
model = \"deepseek/deepseek-v4.1-flash-1017\"

[agents.default]
model_provider = \"openrouter.default\"
risk_profile = \"default\"
runtime_profile = \"default\"

[risk_profiles.default]
level = \"supervised\"

[runtime_profiles.default]
";

pub(crate) fn ensure_config_dir(
    config_dir: &Path,
    app_data: &Path,
    log: &LogFile,
) -> std::io::Result<()> {
    fs::create_dir_all(config_dir)?;
    let config_path = config_dir.join("config.toml");
    if config_path.exists() {
        return Ok(());
    }
    match crate::provider::zeroclaw::render(app_data) {
        Ok(Some(rendered)) => {
            fs::write(&config_path, rendered.text)?;
            log.note("wrote ZeroClaw config from live C4 provider metadata");
            return Ok(());
        }
        Ok(None) => {}
        Err(error) => {
            return Err(std::io::Error::other(format!(
                "provider configuration cannot render the ZeroClaw config: {error}"
            )));
        }
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    if let Some(home) = home {
        let live = PathBuf::from(home).join(".zeroclaw/config.toml");
        if let Ok(text) = fs::read_to_string(&live) {
            if text.to_lowercase().contains("api_key") {
                log.note(&format!(
                    "not copying {} because it contains api_key",
                    live.display()
                ));
            } else {
                let (text, stripped) = crate::provider::strip_hand_set_context_window(&text);
                fs::write(&config_path, text)?;
                log.note(&format!(
                    "copied ZeroClaw config from {}{}",
                    live.display(),
                    if stripped {
                        " and removed the hand-set context_window"
                    } else {
                        ""
                    }
                ));
                return Ok(());
            }
        }
    }
    fs::write(&config_path, DEFAULT_CONFIG)?;
    log.note("wrote the default ZeroClaw config seed");
    Ok(())
}
