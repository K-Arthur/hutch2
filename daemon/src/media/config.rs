//! Media service configuration resolved from the environment and
//! `<app-data>/media/config.json` (used for deterministic tests and presets).

use std::path::{Path, PathBuf};

use crate::json::{self, Json};

const DEFAULT_MAX_JOBS: usize = 1;
const DEFAULT_QUEUE_LIMIT: usize = 16;
const DEFAULT_TIMEOUT_MS: u64 = 600_000;
const DEFAULT_NO_PROGRESS_MS: u64 = 120_000;
/// Renders are background work: run FFmpeg a little below normal priority so
/// the daemon, IPC and the user's own apps stay responsive under load.
const DEFAULT_NICE: u32 = 10;
const CONFIG_KEYS: &[&str] = &[
    "media_bin",
    "ffmpeg",
    "ffprobe",
    "whisper_bin",
    "whisper_model",
    "max_jobs",
    "queue_limit",
    "timeout_ms",
    "no_progress_timeout_ms",
    "hw",
    "stream_copy",
    "relaxed_pin",
    "nice",
    "scratch_dir",
];

#[derive(Clone, Debug)]
pub struct MediaConfig {
    pub host_bin: Option<PathBuf>,
    pub ffmpeg: Option<String>,
    pub ffprobe: Option<String>,
    pub whisper_bin: Option<String>,
    pub whisper_model: Option<String>,
    pub max_jobs: usize,
    pub queue_limit: usize,
    pub timeout_ms: u64,
    pub no_progress_timeout_ms: u64,
    pub hw: String,
    pub stream_copy: String,
    pub relaxed_pin: bool,
    /// `nice` increment for FFmpeg/FFprobe/whisper children; 0 disables.
    pub nice: u32,
    /// Optional render/analysis scratch root; defaults to `<app-data>/media/tmp`.
    pub scratch_dir: Option<PathBuf>,
    /// Where hosts cache the engine inspection (set by `load`).
    pub cache_dir: Option<PathBuf>,
}

impl Default for MediaConfig {
    fn default() -> Self {
        Self {
            host_bin: None,
            ffmpeg: env_nonempty("HUTCH_FFMPEG_BIN"),
            ffprobe: env_nonempty("HUTCH_FFPROBE_BIN"),
            whisper_bin: env_nonempty("HUTCH_WHISPER_BIN"),
            whisper_model: env_nonempty("HUTCH_WHISPER_MODEL"),
            max_jobs: env_usize("HUTCH_MEDIA_MAX_JOBS").unwrap_or(DEFAULT_MAX_JOBS),
            queue_limit: DEFAULT_QUEUE_LIMIT,
            timeout_ms: DEFAULT_TIMEOUT_MS,
            no_progress_timeout_ms: DEFAULT_NO_PROGRESS_MS,
            hw: env_nonempty("HUTCH_MEDIA_HW").unwrap_or_else(|| "auto".to_string()),
            stream_copy: "auto".to_string(),
            relaxed_pin: std::env::var("HUTCH_MEDIA_RELAXED_PIN")
                .is_ok_and(|value| value == "1" || value == "true"),
            nice: DEFAULT_NICE,
            scratch_dir: env_nonempty("HUTCH_MEDIA_SCRATCH_DIR").map(PathBuf::from),
            cache_dir: None,
        }
    }
}

impl MediaConfig {
    pub fn load(app_data: &Path) -> Result<Self, String> {
        let mut config = Self {
            cache_dir: Some(app_data.join("media").join("cache")),
            ..Self::default()
        };
        let path = app_data.join("media").join("config.json");
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(config),
            Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
        };
        let value = json::parse(&text).map_err(|error| format!("media config: {error}"))?;
        let entries = value
            .as_object()
            .ok_or_else(|| "media config must be a JSON object".to_string())?;
        for (key, _) in entries {
            if !CONFIG_KEYS.contains(&key.as_str()) {
                return Err(format!("media config: unknown field {key}"));
            }
        }
        apply_paths(&mut config, app_data, &value)?;
        apply_limits(&mut config, &value)?;
        apply_modes(&mut config, &value)?;
        Ok(config)
    }

    /// Configured scratch root, or `<app-data>/media/tmp` when unset. Relative
    /// values (for example from the environment) resolve under app-data.
    pub fn scratch_root(&self, app_data: &Path) -> PathBuf {
        match &self.scratch_dir {
            Some(path) if path.is_absolute() => path.clone(),
            Some(path) => app_data.join(path),
            None => app_data.join("media").join("tmp"),
        }
    }

    pub fn resolve_host_bin(&self, app_data: &Path) -> Option<PathBuf> {
        if let Some(path) = &self.host_bin {
            return path.is_file().then(|| path.clone());
        }
        if let Some(value) = env_nonempty("HUTCH_MEDIA_BIN") {
            let path = PathBuf::from(value);
            if path.is_file() {
                return Some(path);
            }
        }
        let name = if cfg!(windows) {
            "hutch-media.exe"
        } else {
            "hutch-media"
        };
        let installed = app_data.join("media").join("bin").join(name);
        if installed.is_file() {
            return Some(installed);
        }
        let exe = std::env::current_exe().ok()?;
        let sibling = exe.parent()?.join(name);
        if sibling.is_file() {
            return Some(sibling);
        }
        let workspace = exe.parent()?.parent()?.join(name);
        workspace.is_file().then_some(workspace)
    }
}

fn apply_paths(config: &mut MediaConfig, app_data: &Path, value: &Json) -> Result<(), String> {
    if let Some(value) = optional_string(value, "media_bin")? {
        let path = PathBuf::from(&value);
        config.host_bin = Some(if path.is_absolute() {
            path
        } else {
            app_data.join(path)
        });
    }
    if let Some(value) = optional_string(value, "ffmpeg")? {
        config.ffmpeg = Some(value);
    }
    if let Some(value) = optional_string(value, "ffprobe")? {
        config.ffprobe = Some(value);
    }
    if let Some(value) = optional_string(value, "whisper_bin")? {
        config.whisper_bin = Some(value);
    }
    if let Some(value) = optional_string(value, "whisper_model")? {
        config.whisper_model = Some(value);
    }
    if let Some(value) = optional_string(value, "scratch_dir")? {
        let trimmed = value.trim();
        if trimmed.is_empty() || trimmed.contains('\0') {
            return Err("media config: scratch_dir must be a non-empty path".to_string());
        }
        let path = PathBuf::from(trimmed);
        config.scratch_dir = Some(if path.is_absolute() {
            path
        } else {
            app_data.join(path)
        });
    }
    Ok(())
}

fn apply_limits(config: &mut MediaConfig, value: &Json) -> Result<(), String> {
    if let Some(item) = value.get("max_jobs") {
        config.max_jobs = item
            .as_u64()
            .filter(|n| (1..=4).contains(n))
            .ok_or_else(|| "media config: max_jobs must be 1..=4".to_string())?
            as usize;
    }
    if let Some(item) = value.get("queue_limit") {
        config.queue_limit = item
            .as_u64()
            .filter(|n| (1..=64).contains(n))
            .ok_or_else(|| "media config: queue_limit must be 1..=64".to_string())?
            as usize;
    }
    if let Some(item) = value.get("timeout_ms") {
        config.timeout_ms = item
            .as_u64()
            .filter(|n| (100..=3_600_000).contains(n))
            .ok_or_else(|| "media config: timeout_ms out of range".to_string())?;
    }
    if let Some(item) = value.get("no_progress_timeout_ms") {
        config.no_progress_timeout_ms = item
            .as_u64()
            .filter(|n| (100..=600_000).contains(n))
            .ok_or_else(|| "media config: no_progress_timeout_ms out of range".to_string())?;
    }
    Ok(())
}

fn apply_modes(config: &mut MediaConfig, value: &Json) -> Result<(), String> {
    if let Some(mode) = optional_string(value, "hw")? {
        if !matches!(
            mode.as_str(),
            "auto" | "none" | "cpu" | "nvenc" | "qsv" | "vaapi" | "videotoolbox"
        ) {
            return Err(format!("media config: unsupported hw mode {mode}"));
        }
        config.hw = mode;
    }
    if let Some(mode) = optional_string(value, "stream_copy")? {
        if !matches!(mode.as_str(), "auto" | "never" | "always") {
            return Err(format!("media config: unsupported stream_copy {mode}"));
        }
        config.stream_copy = mode;
    }
    if let Some(value) = value.get("relaxed_pin") {
        config.relaxed_pin = value
            .as_bool()
            .ok_or_else(|| "media config: relaxed_pin must be a boolean".to_string())?;
    }
    if let Some(item) = value.get("nice") {
        config.nice = item
            .as_u64()
            .filter(|n| *n <= 19)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| "media config: nice must be 0..=19".to_string())?;
    }
    Ok(())
}

fn optional_string(value: &Json, key: &str) -> Result<Option<String>, String> {
    match value.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("media config: {key} must be a string")),
    }
}

fn env_nonempty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn env_usize(key: &str) -> Option<usize> {
    std::env::var(key).ok()?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_data_with(config: Option<&str>) -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "hutch-media-config-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(dir.join("media")).unwrap();
        if let Some(text) = config {
            std::fs::write(dir.join("media").join("config.json"), text).unwrap();
        }
        dir
    }

    #[test]
    fn defaults_run_renders_niced_with_an_engine_cache_under_app_data() {
        let dir = app_data_with(None);
        let config = MediaConfig::load(&dir).unwrap();
        assert_eq!(config.nice, 10);
        assert_eq!(config.cache_dir, Some(dir.join("media").join("cache")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn nice_is_configurable_and_bounded() {
        let dir = app_data_with(Some(r#"{"nice":0}"#));
        assert_eq!(MediaConfig::load(&dir).unwrap().nice, 0);
        std::fs::write(dir.join("media").join("config.json"), r#"{"nice":20}"#).unwrap();
        assert!(MediaConfig::load(&dir).unwrap_err().contains("nice"));
        std::fs::write(dir.join("media").join("config.json"), r#"{"nice":"high"}"#).unwrap();
        assert!(MediaConfig::load(&dir).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn host_requests_carry_the_cache_dir_and_nice() {
        let dir = app_data_with(None);
        let config = MediaConfig::load(&dir).unwrap();
        let fields = crate::media::host::engine_fields(&config);
        let get = |name: &str| fields.iter().find(|(key, _)| key == name).map(|(_, v)| v);
        assert_eq!(get("nice").and_then(Json::as_u64), Some(10));
        let cache = get("cache_dir").and_then(Json::as_str).unwrap();
        assert!(cache.ends_with("media/cache"), "{cache}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn scratch_dir_is_configurable_and_resolves_under_app_data() {
        let dir = app_data_with(Some(r#"{"scratch_dir":"render-scratch"}"#));
        let config = MediaConfig::load(&dir).unwrap();
        assert_eq!(config.scratch_root(&dir), dir.join("render-scratch"));
        std::fs::write(
            dir.join("media").join("config.json"),
            r#"{"scratch_dir":"/var/tmp/hutch-scratch"}"#,
        )
        .unwrap();
        let absolute = MediaConfig::load(&dir).unwrap();
        assert_eq!(
            absolute.scratch_root(&dir),
            std::path::PathBuf::from("/var/tmp/hutch-scratch")
        );
        std::fs::write(
            dir.join("media").join("config.json"),
            r#"{"scratch_dir":"   "}"#,
        )
        .unwrap();
        assert!(MediaConfig::load(&dir).unwrap_err().contains("scratch_dir"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
