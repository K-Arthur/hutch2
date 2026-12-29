//! Chrome's full SHA-256, checked once per daemon. Hashing a 300 MB browser
//! takes a moment, so the check starts with the daemon and the first browser
//! call waits for it rather than doing it inside its own time limit.

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};

use super::backend;
use super::locked;

pub(super) struct ChromeCheck {
    pub(super) verified: Mutex<Option<PathBuf>>,
    pub(super) running: Mutex<bool>,
    pub(super) done: Condvar,
}

impl ChromeCheck {
    pub(super) fn begin(app_data: &std::path::Path) -> Arc<Self> {
        let check = Arc::new(Self {
            verified: Mutex::new(None),
            running: Mutex::new(false),
            done: Condvar::new(),
        });
        let installed = backend::Installed::read(app_data)
            .ok()
            .filter(|found| found.check_chrome_stamp().is_ok())
            .map(|found| found.backend);
        if let Some(installed) = installed {
            if backend::chrome_cached(&installed.chrome, &installed.chrome_sha256) {
                *locked(&check.verified) = Some(installed.chrome);
                return check;
            }
            *locked(&check.running) = true;
            let background = Arc::clone(&check);
            let spawned = std::thread::Builder::new()
                .name("hutch-computer-chrome-check".into())
                .spawn(move || background.finish(&installed));
            if spawned.is_err() {
                *locked(&check.running) = false;
            }
        }
        check
    }

    fn finish(&self, installed: &backend::Backend) {
        if backend::verify_chrome(installed).is_ok() {
            backend::remember_chrome(&installed.chrome, &installed.chrome_sha256);
            *locked(&self.verified) = Some(installed.chrome.clone());
        } else {
            backend::forget_chrome(&installed.chrome);
        }
        *locked(&self.running) = false;
        self.done.notify_all();
    }

    /// Waits for a check in flight; checks now when none has passed for
    /// this Chrome. A failed check is not remembered, so it runs again.
    pub(super) fn require(&self, installed: &backend::Backend) -> Result<(), String> {
        let mut running = locked(&self.running);
        while *running {
            running = self
                .done
                .wait(running)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        if locked(&self.verified).as_deref() == Some(installed.chrome.as_path()) {
            return Ok(());
        }
        if backend::chrome_cached(&installed.chrome, &installed.chrome_sha256) {
            *locked(&self.verified) = Some(installed.chrome.clone());
            return Ok(());
        }
        backend::verify_chrome(installed)?;
        backend::remember_chrome(&installed.chrome, &installed.chrome_sha256);
        *locked(&self.verified) = Some(installed.chrome.clone());
        Ok(())
    }

    pub(super) fn state(&self, installed: &backend::Backend) -> &'static str {
        if *locked(&self.running) {
            "checking"
        } else if locked(&self.verified).as_deref() == Some(installed.chrome.as_path()) {
            "ok"
        } else {
            "unchecked"
        }
    }

    /// Forgets the last pass and checks again in the background.
    pub(super) fn restart(self: &Arc<Self>, installed: backend::Backend) {
        let mut running = locked(&self.running);
        if *running {
            return;
        }
        *locked(&self.verified) = None;
        backend::forget_chrome(&installed.chrome);
        *running = true;
        drop(running);
        let background = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("hutch-computer-chrome-check".into())
            .spawn(move || background.finish(&installed));
        if spawned.is_err() {
            *locked(&self.running) = false;
        }
    }
}
