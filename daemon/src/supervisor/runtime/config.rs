use std::fs;
use std::path::{Path, PathBuf};

use crate::supervisor::logs::LogFile;

const DEFAULT_CONFIG: &str = "schema_version = 4

[tools]
optional = [\"*\"]

[providers.models.openrouter.default]
model = \"deepseek/deepseek-v4.1-flash-1017\"
context_window = 1048576

[agents.default]
model_provider = \"openrouter.default\"
risk_profile = \"default\"
runtime_profile = \"default\"

[risk_profiles.default]
level = \"supervised\"

[runtime_profiles.default]
";

pub(crate) fn ensure_config_dir(config_dir: &Path, log: &LogFile) -> std::io::Result<()> {
    fs::create_dir_all(config_dir)?;
    let config_path = config_dir.join("config.toml");
    if config_path.exists() {
        return Ok(());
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
                fs::write(&config_path, text)?;
                log.note(&format!("copied ZeroClaw config from {}", live.display()));
                return Ok(());
            }
        }
    }
    fs::write(&config_path, DEFAULT_CONFIG)?;
    log.note("wrote the default ZeroClaw config seed");
    Ok(())
}
