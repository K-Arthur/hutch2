use std::env;
use std::path::PathBuf;

pub fn app_data_dir() -> PathBuf {
    if let Some(value) = env::var_os("HUTCH_APP_DATA") {
        return PathBuf::from(value);
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = home() {
        return home
            .join("Library")
            .join("Application Support")
            .join("hutch");
    }
    #[cfg(target_os = "windows")]
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("hutch");
    }
    if let Some(xdg) = env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(xdg).join("hutch");
    }
    home()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".local")
        .join("share")
        .join("hutch")
}

fn home() -> Option<PathBuf> {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}
