//! Where each installer puts the engine it carries.

use std::path::{Path, PathBuf};

/// The engine an installer carries: ZeroClaw's own pinned release archive
/// (`zeroclaw-<target>.tar.gz` or `.zip`), which no packaging step rewrites,
/// or a loose `zeroclaw` binary in hand-made layouts. The daemon checks it
/// against the pinned hashes before installing. Installers put resources in
/// `<exe dir>/../lib/Hutch/engine/` on Linux (deb, rpm, AppImage),
/// `<exe dir>/engine/` on Windows and `<exe dir>/../Resources/engine/` on macOS.
pub(crate) fn bundled_engine(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    let mut folders = vec![dir.to_path_buf(), dir.join("engine")];
    if let Some(up) = dir.parent() {
        folders.push(up.join("lib").join("Hutch").join("engine"));
        folders.push(up.join("Resources").join("engine"));
    }
    folders.iter().find_map(|folder| engine_in(folder))
}

fn engine_in(folder: &Path) -> Option<PathBuf> {
    let mut names: Vec<PathBuf> = std::fs::read_dir(folder)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file())
        .filter(|path| {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            name == "zeroclaw"
                || name == "zeroclaw.exe"
                || (name.starts_with("zeroclaw-")
                    && (name.ends_with(".tar.gz") || name.ends_with(".zip")))
        })
        .collect();
    names.sort();
    names.into_iter().next()
}

#[cfg(test)]
mod bundled_engine_tests {
    use super::bundled_engine;

    #[test]
    fn the_engine_is_found_where_each_installer_puts_it() {
        let archive = "zeroclaw-x86_64-unknown-linux-gnu.tar.gz";
        for (case, place, name) in [
            ("beside", "usr/bin", "zeroclaw"),
            ("linux", "usr/lib/Hutch/engine", archive),
            (
                "windows",
                "usr/bin/engine",
                "zeroclaw-x86_64-pc-windows-msvc.zip",
            ),
            ("macos", "usr/Resources/engine", archive),
        ] {
            let dir = std::env::temp_dir().join(format!(
                "hutch-bundled-engine-{case}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            let bin = dir.join("usr/bin");
            std::fs::create_dir_all(&bin).expect("bin");
            std::fs::write(bin.join("hutch-desktop"), b"app").expect("app");
            let app = bin.join("hutch-desktop");
            assert_eq!(bundled_engine(&app), None, "{case}: nothing staged yet");
            let folder = dir.join(place);
            std::fs::create_dir_all(&folder).expect("folder");
            std::fs::write(folder.join("notes.txt"), b"not an engine").expect("other");
            std::fs::write(folder.join(name), b"engine").expect("engine");
            assert_eq!(bundled_engine(&app), Some(folder.join(name)), "{case}");
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}
