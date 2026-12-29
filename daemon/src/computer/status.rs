//! What the person's screens read about browser use (Figma AG, AH): this
//! computer's readiness, the browsers open now, and each assistant's
//! profile folder. Stopping a browser and clearing a profile are the
//! person's actions; the agent bridge offers none of them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use super::backend::{self, Installed};
use super::{ChromeCheck, Computer, Failure, fail, locked};
use crate::json::Json;

const INSTALL: &str = "Install it with `hutch-daemon computer install`.";

fn row(id: &str, title: &str, state: &str, detail: impl Into<String>) -> Json {
    Json::object(vec![
        ("id", Json::string(id)),
        ("title", Json::string(title)),
        ("state", Json::string(state)),
        ("detail", Json::string(detail.into())),
    ])
}

/// The display session the daemon was started in, as its environment says.
fn display_session() -> String {
    let env = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    match (
        env("XDG_SESSION_TYPE"),
        env("WAYLAND_DISPLAY"),
        env("DISPLAY"),
    ) {
        (Some(kind), _, _) => format!("{kind} session"),
        (None, Some(_), _) => "Wayland session".to_string(),
        (None, None, Some(_)) => "X11 session".to_string(),
        (None, None, None) => "no display session".to_string(),
    }
}

/// Whether the installed agent-browser is the pinned build.
fn helper_row(installed: &Result<Installed, String>) -> Json {
    match installed {
        Ok(found) => match found.check_helper() {
            Ok(()) => row(
                "browser_helper",
                "Browser helper",
                "ok",
                format!(
                    "agent-browser {} matches Hutch's pinned build.",
                    crate::versions::AGENT_BROWSER_VERSION
                ),
            ),
            Err(error) => row(
                "browser_helper",
                "Browser helper",
                "needs",
                format!("{error}. {INSTALL}"),
            ),
        },
        Err(error) if error.contains("no pinned") => row(
            "browser_helper",
            "Browser helper",
            "unavailable",
            format!("{error}."),
        ),
        Err(_) => row(
            "browser_helper",
            "Browser helper",
            "needs",
            format!("Not installed. {INSTALL}"),
        ),
    }
}

impl ChromeCheck {
    fn state(&self, installed: &backend::Backend) -> &'static str {
        if *locked(&self.running) {
            "checking"
        } else if locked(&self.verified).as_deref() == Some(installed.chrome.as_path()) {
            "ok"
        } else {
            "unchecked"
        }
    }

    /// Forgets the last pass and checks again in the background.
    fn restart(self: &Arc<Self>, installed: backend::Backend) {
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

impl Computer {
    /// One row per thing browser use needs here: `ok`, `needs` (the person
    /// can fix it), `checking`, or `unavailable` (not in this version).
    pub fn diagnostics(&self) -> Json {
        let installed = Installed::read(&self.app_data);
        let helper = helper_row(&installed);
        let chrome = match &installed {
            Ok(found) => self.chrome_row(found),
            Err(_) => row(
                "chrome",
                "Chrome for Testing",
                "needs",
                format!("Installed together with the browser helper. {INSTALL}"),
            ),
        };
        let os = std::env::consts::OS;
        Json::object(vec![(
            "rows",
            Json::Array(vec![
                row(
                    "this_computer",
                    "This computer",
                    "ok",
                    format!(
                        "{os} · {}. The Hutch browser runs without a window, so it needs no display.",
                        display_session()
                    ),
                ),
                row(
                    "desktop",
                    "Desktop control",
                    "unavailable",
                    "Agents working on your own screen and apps (level 1) is not in this version.",
                ),
                helper,
                chrome,
            ]),
        )])
    }

    fn chrome_row(&self, found: &Installed) -> Json {
        let path = found.backend.chrome.display();
        if let Err(error) = found.check_chrome_stamp() {
            return row(
                "chrome",
                "Chrome for Testing",
                "needs",
                format!("{error}. {INSTALL}"),
            );
        }
        match self.chrome_check.state(&found.backend) {
            "checking" => row(
                "chrome",
                "Chrome for Testing",
                "checking",
                format!("Checking Chrome at {path} against the hash recorded at install."),
            ),
            "ok" => row(
                "chrome",
                "Chrome for Testing",
                "ok",
                format!("Chrome at {path} matches the hash recorded at install."),
            ),
            _ => row(
                "chrome",
                "Chrome for Testing",
                "needs",
                format!(
                    "Chrome at {path} did not match, or has not been checked since Hutch started. Check again to verify it."
                ),
            ),
        }
    }

    /// Checks Chrome again in the background and returns the rows as they
    /// stand now.
    pub fn refresh(&self) -> Json {
        if let Ok(found) = Installed::read(&self.app_data) {
            self.chrome_check.restart(found.backend);
        }
        self.diagnostics()
    }

    /// The browsers open now. A browser in the middle of a step reports
    /// `busy` without waiting for the step.
    pub fn sessions(&self) -> Json {
        let mut items: Vec<Json> = locked(&self.sessions)
            .iter()
            .map(|(bot, session)| match session.try_lock() {
                Ok(guard) => Json::object(vec![
                    ("bot_id", Json::string(bot)),
                    ("run_id", Json::from(guard.lease.clone())),
                    ("busy", Json::from(false)),
                    (
                        "idle_seconds",
                        Json::from(Instant::now().duration_since(guard.last_used).as_secs()),
                    ),
                    ("url", Json::from(guard.page.url.clone())),
                ]),
                Err(_) => Json::object(vec![
                    ("bot_id", Json::string(bot)),
                    ("run_id", Json::Null),
                    ("busy", Json::from(true)),
                    ("idle_seconds", Json::from(0u64)),
                    ("url", Json::Null),
                ]),
            })
            .collect();
        items.sort_by_key(|item| {
            item.get("bot_id")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string()
        });
        Json::Array(items)
    }

    /// Closes an assistant's browser at the person's word. The run that held
    /// it gets a fresh browser if it acts again. `false` when none was open.
    pub fn stop(&self, bot_id: &str) -> bool {
        let lease = locked(&self.sessions).get(bot_id).map(|session| {
            session
                .try_lock()
                .ok()
                .and_then(|guard| guard.lease.clone())
        });
        match lease {
            Some(lease) => {
                self.end(bot_id, lease.as_deref().unwrap_or(""), "stopped by you");
                true
            }
            None => false,
        }
    }

    fn profile_dirs(&self, bot_id: &str) -> [PathBuf; 2] {
        let root = backend::computer_dir(&self.app_data);
        [
            root.join("profiles").join(bot_id),
            root.join("homes").join(bot_id),
        ]
    }

    /// Whether the assistant's profile folder exists, and its size on disk.
    pub fn profile(&self, bot_id: &str) -> Json {
        let [profile, _] = self.profile_dirs(bot_id);
        let closing = locked(&self.closing).contains(bot_id);
        Json::object(vec![
            ("exists", Json::from(profile.is_dir())),
            ("bytes", Json::from(folder_bytes(&profile))),
            (
                "open",
                Json::from(self.existing(bot_id).is_some() || closing),
            ),
        ])
    }

    /// Deletes the assistant's profile and home folders, which signs it out
    /// of every site. Refused while its browser is open or still closing;
    /// the start lock stops a browser from opening while the folders go.
    pub fn clear_profile(&self, bot_id: &str) -> Result<bool, Failure> {
        let _starting = locked(&self.starting);
        if self.existing(bot_id).is_some() || locked(&self.closing).contains(bot_id) {
            return Err(fail(
                409,
                "browser_open",
                "this assistant's browser is open; stop it first",
            ));
        }
        let mut cleared = false;
        for dir in self.profile_dirs(bot_id) {
            if dir.is_dir() {
                std::fs::remove_dir_all(&dir).map_err(|error| {
                    fail(
                        500,
                        "profile_clear_failed",
                        format!("cannot delete {}: {error}", dir.display()),
                    )
                })?;
                cleared = true;
            }
        }
        Ok(cleared)
    }
}

/// Bytes in a folder, symbolic links not followed.
fn folder_bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => folder_bytes(&entry.path()),
            Ok(kind) if kind.is_file() => entry.metadata().map(|meta| meta.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}
