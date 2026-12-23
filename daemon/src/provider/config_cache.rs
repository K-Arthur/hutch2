//! Provider and router configuration snapshots. Reads serve the last loaded
//! snapshot; config write seams bump the generation and raw file changes
//! move the metadata stamp, so each read reloads once on a change instead of
//! every request parsing files from disk.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use super::store_config::{
    LoadedConfig, load_config, load_providers, load_router_config, providers_dir, router_path,
};
use super::types::{ProviderRecord, RouterConfig};

static CONFIG_GENERATION: AtomicU64 = AtomicU64::new(1);
type Stamp = (u64, String);
type Cached<T> = RwLock<Option<(Stamp, T)>>;

pub(crate) fn invalidate_config() {
    CONFIG_GENERATION.fetch_add(1, Ordering::SeqCst);
}

pub(crate) fn generation() -> u64 {
    CONFIG_GENERATION.load(Ordering::SeqCst)
}

fn cached<T: Clone>(lock: &Cached<T>, stamp: &Stamp) -> Option<T> {
    let guard = match lock.read() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    guard
        .as_ref()
        .filter(|(cached_stamp, _)| cached_stamp == stamp)
        .map(|(_, value)| value.clone())
}

fn remember<T>(lock: &Cached<T>, stamp: Stamp, value: T) {
    let mut guard = match lock.write() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    *guard = Some((stamp, value));
}

#[derive(Default)]
pub(crate) struct ConfigCache {
    loaded: Cached<Arc<LoadedConfig>>,
    providers: Cached<Arc<BTreeMap<String, ProviderRecord>>>,
    router: Cached<Option<Arc<RouterConfig>>>,
}

impl ConfigCache {
    pub(crate) fn loaded(&self, app_data: &Path) -> Result<Arc<LoadedConfig>, String> {
        let stamp = (
            CONFIG_GENERATION.load(Ordering::SeqCst),
            config_stamp(app_data),
        );
        if let Some(value) = cached(&self.loaded, &stamp) {
            return Ok(value);
        }
        let value = Arc::new(load_config(app_data)?);
        remember(&self.loaded, stamp, Arc::clone(&value));
        Ok(value)
    }

    pub(crate) fn providers(
        &self,
        app_data: &Path,
    ) -> Result<Arc<BTreeMap<String, ProviderRecord>>, String> {
        let stamp = (
            CONFIG_GENERATION.load(Ordering::SeqCst),
            providers_stamp(app_data),
        );
        if let Some(value) = cached(&self.providers, &stamp) {
            return Ok(value);
        }
        let value = Arc::new(load_providers(app_data)?);
        remember(&self.providers, stamp, Arc::clone(&value));
        Ok(value)
    }

    pub(crate) fn router(&self, app_data: &Path) -> Result<Option<Arc<RouterConfig>>, String> {
        let stamp = (
            CONFIG_GENERATION.load(Ordering::SeqCst),
            router_stamp(app_data),
        );
        if let Some(value) = cached(&self.router, &stamp) {
            return Ok(value);
        }
        let value = if router_path(app_data).exists() {
            Some(Arc::new(load_router_config(app_data)?))
        } else {
            None
        };
        remember(&self.router, stamp, value.clone());
        Ok(value)
    }
}

fn file_stamp(path: &Path) -> String {
    match std::fs::metadata(path) {
        Ok(metadata) => {
            let modified = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| format!("{}.{}", duration.as_secs(), duration.subsec_nanos()))
                .unwrap_or_else(|| "unknown".to_string());
            format!("{}:{}:{}", path.display(), metadata.len(), modified)
        }
        Err(_) => format!("{}:missing", path.display()),
    }
}

fn dir_stamp(directory: &Path) -> String {
    let mut entries: Vec<String> = match std::fs::read_dir(directory) {
        Ok(read) => read
            .flatten()
            .map(|entry| file_stamp(&entry.path()))
            .collect(),
        Err(_) => vec![format!("{}:missing", directory.display())],
    };
    entries.sort();
    entries.join("|")
}

fn providers_stamp(app_data: &Path) -> String {
    dir_stamp(&providers_dir(app_data))
}

fn router_stamp(app_data: &Path) -> String {
    file_stamp(&router_path(app_data))
}

fn config_stamp(app_data: &Path) -> String {
    format!("{}|{}", router_stamp(app_data), providers_stamp(app_data))
}
