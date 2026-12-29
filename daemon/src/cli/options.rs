use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use hutch_daemon::supervisor::Pin;
use hutch_daemon::supervisor::paths;

const FLAGS: &[&str] = &[
    "json",
    "reinstall",
    "no-run",
    "no-health",
    "needs-tools",
    "needs-structured-outputs",
    "background",
    "zdr",
    "force",
    "keychain",
    "release",
];

pub struct Options {
    values: HashMap<String, Vec<String>>,
    flags: HashSet<String>,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let mut values: HashMap<String, Vec<String>> = HashMap::new();
        let mut flags = HashSet::new();
        let mut index = 0;
        while index < args.len() {
            let argument = &args[index];
            let name = argument
                .strip_prefix("--")
                .ok_or_else(|| format!("unexpected argument {argument}"))?;
            if let Some((key, value)) = name.split_once('=') {
                values
                    .entry(key.to_string())
                    .or_default()
                    .push(value.to_string());
                index += 1;
                continue;
            }
            if FLAGS.contains(&name) {
                flags.insert(name.to_string());
                index += 1;
                continue;
            }
            let value = args
                .get(index + 1)
                .ok_or_else(|| format!("--{name} needs a value"))?;
            values
                .entry(name.to_string())
                .or_default()
                .push(value.clone());
            index += 2;
        }
        Ok(Self { values, flags })
    }

    pub fn value(&self, key: &str) -> Option<&str> {
        self.values
            .get(key)
            .and_then(|values| values.last())
            .map(String::as_str)
    }

    pub fn values(&self, key: &str) -> Vec<&str> {
        self.values
            .get(key)
            .map(|values| values.iter().map(String::as_str).collect())
            .unwrap_or_default()
    }

    pub fn flag(&self, key: &str) -> bool {
        self.flags.contains(key)
    }

    pub fn headers(&self) -> Result<Vec<(String, String)>, String> {
        self.values("header")
            .into_iter()
            .map(|raw| {
                let (name, value) = raw
                    .split_once('=')
                    .ok_or_else(|| "--header must be NAME=VALUE".to_string())?;
                if name.is_empty() {
                    return Err("--header name must not be empty".to_string());
                }
                Ok((name.to_string(), value.to_string()))
            })
            .collect()
    }

    pub fn app_data(&self) -> Result<PathBuf, String> {
        match self.value("app-data") {
            Some(path) => Ok(PathBuf::from(path)),
            None => paths::app_data_dir().map_err(|error| error.to_string()),
        }
    }

    /// The known pin (the release for this target, or the S0.1 source build)
    /// whose size matches `source`. Install still checks the full hash.
    fn known_pin_for(source: &str) -> Pin {
        let size = std::fs::metadata(source).map(|m| m.len()).ok();
        let known = [Pin::zeroclaw_spike(), Pin::source_build()];
        known
            .iter()
            .find(|pin| Some(pin.size) == size)
            .cloned()
            .unwrap_or_else(Pin::zeroclaw_spike)
    }

    pub fn pin(&self) -> Result<Pin, String> {
        let version = self.value("version");
        let commit = self.value("commit");
        let size = self.value("size");
        let sha256 = self.value("sha256");
        if version.is_none() && commit.is_none() && size.is_none() && sha256.is_none() {
            return Ok(match self.value("source") {
                Some(source) => Self::known_pin_for(source),
                None => Pin::zeroclaw_spike(),
            });
        }
        let version = version.ok_or("--version is required with a custom pin")?;
        let commit = commit.ok_or("--commit is required with a custom pin")?;
        let size = size
            .ok_or("--size is required with a custom pin")?
            .parse::<u64>()
            .map_err(|_| "--size must be a number".to_string())?;
        let sha256 = sha256.ok_or("--sha256 is required with a custom pin")?;
        Pin::new(version, commit, size, sha256).map_err(|error| error.to_string())
    }

    pub fn u64(&self, key: &str, default: u64) -> Result<u64, String> {
        match self.value(key) {
            Some(text) => text
                .parse()
                .map_err(|_| format!("--{key} must be a number")),
            None => Ok(default),
        }
    }

    pub fn optional_u64(&self, key: &str) -> Result<Option<u64>, String> {
        match self.value(key) {
            Some(_) => self.u64(key, 0).map(Some),
            None => Ok(None),
        }
    }
}
