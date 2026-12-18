//! Shared policy-file snapshot. Decisions and read routes clone the current
//! immutable snapshot; `reload` swaps it so the existing caps write seam still
//! takes effect without a restart. Direct edits to policy files move the
//! metadata stamp and are picked up once instead of re-parsing every request.

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use super::config::PolicyFiles;

struct CachedFiles {
    stamp: String,
    files: Arc<PolicyFiles>,
}

pub(crate) struct PolicySnapshot {
    app_data: PathBuf,
    inner: RwLock<CachedFiles>,
}

impl PolicySnapshot {
    pub(crate) fn load(app_data: &Path) -> Arc<Self> {
        let stamp = policy_stamp(app_data);
        let files = Arc::new(PolicyFiles::load(app_data));
        Arc::new(Self {
            app_data: app_data.to_path_buf(),
            inner: RwLock::new(CachedFiles { stamp, files }),
        })
    }

    pub(crate) fn files(&self) -> Arc<PolicyFiles> {
        let stamp = policy_stamp(&self.app_data);
        if let Some(files) = cached(&self.inner, &stamp) {
            return files;
        }
        let files = Arc::new(PolicyFiles::load(&self.app_data));
        store(
            &self.inner,
            policy_stamp(&self.app_data),
            Arc::clone(&files),
        );
        files
    }

    pub(crate) fn reload(&self) -> Arc<PolicyFiles> {
        let files = Arc::new(PolicyFiles::load(&self.app_data));
        store(
            &self.inner,
            policy_stamp(&self.app_data),
            Arc::clone(&files),
        );
        files
    }
}

fn cached(lock: &RwLock<CachedFiles>, stamp: &str) -> Option<Arc<PolicyFiles>> {
    let guard = match lock.read() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    (guard.stamp == stamp).then(|| Arc::clone(&guard.files))
}

fn store(lock: &RwLock<CachedFiles>, stamp: String, files: Arc<PolicyFiles>) {
    let mut guard = match lock.write() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    *guard = CachedFiles { stamp, files };
}

fn policy_stamp(app_data: &Path) -> String {
    let policy = app_data.join("policy").join("policy.json");
    let profiles = app_data.join("policy").join("profiles");
    format!("{}|{}", file_stamp(&policy), dir_stamp(&profiles))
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
