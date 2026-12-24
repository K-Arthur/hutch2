//! Cached saved-secret resolution for the scrub boundary.
//!
//! Resolving every configured reference (including keychain subprocesses)
//! on every proxied model request is pure overhead while configuration is
//! unchanged. The cache is keyed by the provider config generation plus the
//! size/mtime stamp of every file that supplies secret references.

use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use super::SecretScrub;

pub(super) struct ScrubCache {
    entry: Mutex<Option<(String, Result<SecretScrub, String>)>>,
}

impl ScrubCache {
    pub(super) fn new() -> Self {
        Self {
            entry: Mutex::new(None),
        }
    }

    pub(super) fn collect(
        &self,
        app_data: &Path,
        load: impl FnOnce() -> Result<SecretScrub, String>,
    ) -> Result<SecretScrub, String> {
        self.collect_stamped(config_stamp(app_data), load)
    }

    /// `collect` for a stamp the caller worked out: the reuse rule on its own, apart
    /// from what the stamp is made of (which includes a process-wide counter that
    /// other threads, and other tests in one process, may bump at any time).
    pub(super) fn collect_stamped(
        &self,
        stamp: String,
        load: impl FnOnce() -> Result<SecretScrub, String>,
    ) -> Result<SecretScrub, String> {
        {
            let mut guard = self.lock();
            if let Some((cached_stamp, cached)) = guard.as_ref()
                && *cached_stamp == stamp
            {
                return cached.clone();
            }
            let value = load();
            if value.is_ok() {
                *guard = Some((stamp, value.clone()));
            }
            value
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<(String, Result<SecretScrub, String>)>> {
        match self.entry.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

fn config_stamp(app_data: &Path) -> String {
    let generation = crate::provider::config_cache::generation();
    let providers = dir_stamp(&app_data.join("providers"));
    let channels = file_stamp(&crate::channels::config::config_path(app_data));
    let subscriptions = dir_stamp(&app_data.join("subscriptions"));
    let devices = file_stamp(&app_data.join("push").join("devices.json"));
    format!("{generation}|{providers}|{channels}|{subscriptions}|{devices}")
}

fn dir_stamp(directory: &Path) -> String {
    let mut entries: Vec<String> = match fs::read_dir(directory) {
        Ok(read) => read
            .flatten()
            .map(|entry| file_stamp(&entry.path()))
            .collect(),
        Err(_) => vec![format!("{}:missing", directory.display())],
    };
    entries.sort();
    entries.join("|")
}

fn file_stamp(path: &Path) -> String {
    match fs::metadata(path) {
        Ok(metadata) => {
            let modified = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|duration| format!("{}.{}", duration.as_secs(), duration.subsec_nanos()))
                .unwrap_or_else(|| "unknown".to_string());
            format!("{}:{}:{modified}", path.display(), metadata.len())
        }
        Err(_) => format!("{}:missing", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Other unit tests in the same process call `invalidate_config()`, which bumps
    /// the generation this cache is keyed by. The cache must not depend on it
    /// standing still between two reads of the test.
    #[test]
    fn the_cache_logic_does_not_depend_on_the_process_wide_generation() {
        let root = std::env::temp_dir().join(format!(
            "hutch-scrub-cache-gen-{}-{}",
            std::process::id(),
            crate::time::unix_millis()
        ));
        std::fs::create_dir_all(root.join("providers")).expect("dir");
        let cache = ScrubCache::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let load = || {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(SecretScrub::new(vec!["secret-a".to_string()]))
        };
        cache
            .collect_stamped("same".to_string(), load)
            .expect("first");
        crate::provider::config_cache::invalidate_config();
        cache
            .collect_stamped("same".to_string(), load)
            .expect("cached");
        assert_eq!(calls.load(Ordering::SeqCst), 1, "the same stamp is reused");
        cache
            .collect_stamped("other".to_string(), load)
            .expect("changed");
        assert_eq!(calls.load(Ordering::SeqCst), 2, "a different stamp reloads");
        let first = config_stamp(&root);
        std::fs::write(root.join("providers/test.json"), "{}").expect("change");
        assert_ne!(
            first,
            config_stamp(&root),
            "a provider file changes the stamp"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
