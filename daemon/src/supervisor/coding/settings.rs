use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::supervisor::coding::CodingError;

#[derive(Clone, Debug)]
pub struct CodingSettings {
    pub binary: Option<PathBuf>,
    pub start_timeout: Duration,
    pub turn_timeout: Duration,
    pub teardown_timeout: Duration,
}

impl CodingSettings {
    pub fn resolve_binary(&self) -> PathBuf {
        if let Some(binary) = &self.binary {
            return binary.clone();
        }
        match std::env::var_os("HUTCH_OPENCODE_BIN") {
            Some(value) if !value.is_empty() => PathBuf::from(value),
            _ => PathBuf::from("opencode"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct RunDirs {
    pub opencode_config_home: PathBuf,
    pub opencode_data_home: PathBuf,
    pub opencode_cache_home: PathBuf,
    pub opencode_state_home: PathBuf,
    pub config_path: PathBuf,
    pub baseline_dir: PathBuf,
    pub trace_path: PathBuf,
    pub diff_json: PathBuf,
    pub diff_patch: PathBuf,
    pub stderr_log: PathBuf,
    pub outside_baseline_dir: PathBuf,
}

impl RunDirs {
    pub fn new(app_data: &Path, run_id: &str) -> Self {
        let run_dir = app_data.join("coding").join("runs").join(run_id);
        let opencode_config_home = run_dir.join("opencode/config");
        let opencode_data_home = run_dir.join("opencode/data");
        let opencode_cache_home = run_dir.join("opencode/cache");
        let opencode_state_home = run_dir.join("opencode/state");
        let config_path = opencode_config_home.join("opencode/opencode.json");
        let baseline_dir = run_dir.join("baseline");
        let trace_path = run_dir.join("trace.jsonl");
        let diff_json = run_dir.join("diff.json");
        let diff_patch = run_dir.join("diff.patch");
        let stderr_log = run_dir.join("opencode.stderr.log");
        let outside_baseline_dir = run_dir.join("outside-baseline");
        Self {
            opencode_config_home,
            opencode_data_home,
            opencode_cache_home,
            opencode_state_home,
            config_path,
            baseline_dir,
            trace_path,
            diff_json,
            diff_patch,
            stderr_log,
            outside_baseline_dir,
        }
    }

    pub fn create(&self) -> io::Result<()> {
        std::fs::create_dir_all(self.opencode_config_home.join("opencode"))?;
        std::fs::create_dir_all(&self.opencode_data_home)?;
        std::fs::create_dir_all(&self.opencode_cache_home)?;
        std::fs::create_dir_all(&self.opencode_state_home)?;
        std::fs::create_dir_all(&self.baseline_dir)?;
        std::fs::create_dir_all(&self.outside_baseline_dir)?;
        if let Some(parent) = self.trace_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Ok(())
    }

    pub fn environment(&self, proxy_key: &str) -> Vec<(String, String)> {
        vec![
            (
                "XDG_CONFIG_HOME".to_string(),
                self.opencode_config_home.to_string_lossy().to_string(),
            ),
            (
                "XDG_DATA_HOME".to_string(),
                self.opencode_data_home.to_string_lossy().to_string(),
            ),
            (
                "XDG_CACHE_HOME".to_string(),
                self.opencode_cache_home.to_string_lossy().to_string(),
            ),
            (
                "XDG_STATE_HOME".to_string(),
                self.opencode_state_home.to_string_lossy().to_string(),
            ),
            ("HUTCH_CODING_PROXY_KEY".to_string(), proxy_key.to_string()),
            ("OPENCODE_DISABLE_AUTOUPDATE".to_string(), "1".to_string()),
            ("OPENCODE_DISABLE_CLAUDE_CODE".to_string(), "1".to_string()),
            (
                "OPENCODE_CONFIG_PROJECT_DISABLE".to_string(),
                "1".to_string(),
            ),
            ("PYTHONDONTWRITEBYTECODE".to_string(), "1".to_string()),
        ]
    }
}

pub(crate) fn select_model(app_data: &Path, bot_id: &str) -> Result<(String, String), CodingError> {
    use crate::provider::Difficulty;

    let config = crate::provider::load_config(app_data).map_err(|error| {
        CodingError::new(
            "config_missing",
            format!("provider/router configuration is missing: {error}"),
        )
    })?;
    if let Some(choice) = config.router.bots.get(bot_id)
        && let (Some(provider), Some(model)) = (choice.provider.as_ref(), choice.model.as_ref())
        && config
            .providers
            .get(provider)
            .and_then(|record| record.model(model))
            .is_some()
    {
        return Ok((provider.clone(), model.clone()));
    }
    let rule = config
        .router
        .difficulty_rules
        .iter()
        .find(|rule| rule.difficulty == Difficulty::Standard)
        .ok_or_else(|| {
            CodingError::new("config_missing", "router has no standard difficulty rule")
        })?;
    if let (Some(provider), Some(model)) = (rule.provider.as_ref(), rule.model.as_ref())
        && config
            .providers
            .get(provider)
            .and_then(|record| record.model(model))
            .is_some()
    {
        return Ok((provider.clone(), model.clone()));
    }
    for provider_id in &config.router.provider_order {
        if let Some(record) = config.providers.get(provider_id)
            && let Some(model) = record.models.iter().find(|model| model.tier == rule.tier)
        {
            return Ok((provider_id.clone(), model.id.clone()));
        }
    }
    for (provider_id, record) in &config.providers {
        if let Some(model) = record.models.iter().find(|model| model.tier == rule.tier) {
            return Ok((provider_id.clone(), model.id.clone()));
        }
    }
    Err(CodingError::new(
        "config_missing",
        format!("no routing model is configured for bot {bot_id}"),
    ))
}

pub fn resolve_workspace(app_data: &Path, workspace: &str) -> Result<PathBuf, CodingError> {
    if workspace.trim().is_empty() {
        return Err(CodingError::invalid(
            "the bot workspace is empty; refusing to start a coding session",
        ));
    }
    let path = Path::new(workspace);
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        app_data.join(path)
    };
    let canonical = std::fs::canonicalize(&joined).map_err(|error| {
        CodingError::new(
            "workspace_missing",
            format!(
                "bot workspace {} is not accessible: {error}",
                joined.display()
            ),
        )
    })?;
    if !canonical.is_dir() {
        return Err(CodingError::new(
            "workspace_missing",
            format!("bot workspace {} is not a directory", canonical.display()),
        ));
    }
    Ok(canonical)
}
