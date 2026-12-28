use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::setup;

pub fn permissions(app_data: &Path) -> Value {
    let workspace = setup::read_workspace(app_data);
    let grant = workspace
        .as_deref()
        .map(|path| format!("Chosen folder: {path}"))
        .unwrap_or_else(|| "No folder chosen yet.".to_string());
    json!({
        "platform": platform_name(),
        "tested_here": cfg!(target_os = "linux"),
        "minimum_set": [
            {
                "id": "workspace",
                "name": "Workspace folder access",
                "state": if workspace.is_some() { "granted" } else { "needed" },
                "explanation": grant,
                "if_no": "Without a folder, Hutch has no place to read or write for the first run."
            },
            {
                "id": "network",
                "name": "Provider network use",
                "state": "in_context",
                "explanation": "Only the provider you chose is contacted, and only when a run or test call is made. A local model uses no network.",
                "if_no": "A cloud provider cannot answer; choose a local model or skip setup."
            }
        ],
        "not_requested": [
            "Screen Recording",
            "Accessibility",
            "Full Disk Access",
            "Automation",
            "Input Monitoring"
        ],
        "mechanism": platform_mechanism(),
    })
}

fn platform_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

fn platform_mechanism() -> &'static str {
    if cfg!(target_os = "macos") {
        "The folder is chosen through the macOS folder panel. TCC grants are only requested by a feature that needs one; the first run does not."
    } else if cfg!(target_os = "windows") {
        "The folder is chosen through the Windows folder picker. UAC and Defender prompts only appear if Windows raises them."
    } else {
        "The folder is chosen through the desktop's native folder dialog. Linux has no per-folder TCC equivalent; the choice is the grant."
    }
}

pub fn choose_workspace() -> Result<String, String> {
    if cfg!(target_os = "macos") {
        return run_picker(
            "osascript",
            &[
                "-e",
                "POSIX path of (choose folder with prompt \"Choose the folder Hutch can work in\")",
            ],
        );
    }
    if cfg!(target_os = "windows") {
        let script = "Add-Type -AssemblyName System.Windows.Forms; \
            $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
            if ($d.ShowDialog() -eq 'OK') { $d.SelectedPath }";
        return run_picker("powershell", &["-NoProfile", "-Command", script]);
    }
    match run_picker(
        "zenity",
        &[
            "--file-selection",
            "--directory",
            "--title=Choose the folder Hutch can work in",
        ],
    ) {
        Ok(path) => Ok(path),
        Err(zenity) => run_picker(
            "kdialog",
            &[
                "--getexistingdirectory",
                ".",
                "--title",
                "Choose the folder Hutch can work in",
            ],
        )
        .map_err(|kdialog| format!("{zenity}; {kdialog}; type the folder path instead.")),
    }
}

pub fn choose_file() -> Result<String, String> {
    if cfg!(target_os = "macos") {
        return run_picker(
            "osascript",
            &[
                "-e",
                "POSIX path of (choose file with prompt \"Choose a file for Hutch\")",
            ],
        );
    }
    if cfg!(target_os = "windows") {
        let script = "Add-Type -AssemblyName System.Windows.Forms; \
            $d = New-Object System.Windows.Forms.OpenFileDialog; \
            if ($d.ShowDialog() -eq 'OK') { $d.FileName }";
        return run_picker("powershell", &["-NoProfile", "-Command", script]);
    }
    match run_picker(
        "zenity",
        &["--file-selection", "--title=Choose a file for Hutch"],
    ) {
        Ok(path) => Ok(path),
        Err(zenity) => run_picker(
            "kdialog",
            &[
                "--getopenfilename",
                ".",
                "--title",
                "Choose a file for Hutch",
            ],
        )
        .map_err(|kdialog| format!("{zenity}; {kdialog}; type the file path instead.")),
    }
}

pub fn choose_save_path(default_name: &str, filter: &str) -> Result<Option<String>, String> {
    let safe_name = sanitize_default_name(default_name);
    if cfg!(target_os = "macos") {
        let script = format!(
            "POSIX path of (choose file name with prompt \"Export session\" default name \"{safe_name}\")"
        );
        return run_save_picker("osascript", &["-e", &script]);
    }
    if cfg!(target_os = "windows") {
        let escaped_name = safe_name.replace('\'', "''");
        let escaped_filter = filter.replace('\'', "''");
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; \
             $d = New-Object System.Windows.Forms.SaveFileDialog; \
             $d.Title = 'Export session'; \
             $d.FileName = '{escaped_name}'; \
             $d.Filter = '{escaped_filter}'; \
             if ($d.ShowDialog() -eq 'OK') {{ $d.FileName }}"
        );
        return run_save_picker("powershell", &["-NoProfile", "-Command", &script]);
    }
    let filename_arg = format!("--filename={safe_name}");
    let filter_arg = format!("--file-filter={filter}");
    match run_save_picker(
        "zenity",
        &[
            "--file-selection",
            "--save",
            "--confirm-overwrite",
            "--title=Export session",
            &filename_arg,
            &filter_arg,
        ],
    ) {
        Ok(result) => Ok(result),
        Err(zenity) => run_save_picker(
            "kdialog",
            &[
                "--getsavefilename",
                &safe_name,
                filter,
                "--title",
                "Export session",
            ],
        )
        .map_err(|kdialog| format!("{zenity}; {kdialog}")),
    }
}

fn run_save_picker(program: &str, args: &[&str]) -> Result<Option<String>, String> {
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .map_err(|error| format!("{program} is not available: {error}"))?;
    parse_save_picker(
        program,
        output.status.code(),
        output.status.success(),
        &String::from_utf8_lossy(&output.stdout),
        &String::from_utf8_lossy(&output.stderr),
    )
}

pub(crate) fn parse_save_picker(
    program: &str,
    code: Option<i32>,
    success: bool,
    stdout: &str,
    stderr: &str,
) -> Result<Option<String>, String> {
    if success {
        let path = stdout.trim().to_string();
        return Ok((!path.is_empty()).then_some(path));
    }
    let lower = stderr.to_ascii_lowercase();
    if code == Some(1)
        && stdout.trim().is_empty()
        && (lower.trim().is_empty() || lower.contains("cancel"))
    {
        return Ok(None);
    }
    Err(format!("{program} did not return a save path"))
}

pub(crate) fn sanitize_default_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = base
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-').trim_matches('.');
    if trimmed.is_empty() || trimmed == ".." {
        "export".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn open_folder(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path)
        .map_err(|error| format!("cannot open {}: {error}", path.display()))?;
    launch_opener(path)
}

pub fn open_path(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("{} no longer exists.", path.display()));
    }
    launch_opener(path)
}

/// Open an https sign-in URL in the user's browser. Only http(s) URLs are
/// accepted so a daemon response can never hand the OS a local file or scheme.
pub fn open_url(url: &str) -> Result<(), String> {
    let url = url.trim();
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("only http(s) sign-in URLs can be opened".to_string());
    }
    if std::env::var("HUTCH_NO_BROWSER").is_ok_and(|value| value == "1") {
        return Err("browser launch disabled by HUTCH_NO_BROWSER".to_string());
    }
    let (program, args): (&str, Vec<&str>) = if cfg!(target_os = "macos") {
        ("open", vec![url])
    } else if cfg!(target_os = "windows") {
        ("cmd", vec!["/C", "start", "", url])
    } else {
        ("xdg-open", vec![url])
    };
    std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("cannot open the sign-in page: {error}"))
}

fn launch_opener(path: &Path) -> Result<(), String> {
    let (program, arg) = if cfg!(target_os = "macos") {
        ("open", path.as_os_str())
    } else if cfg!(target_os = "windows") {
        ("explorer", path.as_os_str())
    } else {
        ("xdg-open", path.as_os_str())
    };
    std::process::Command::new(program)
        .arg(arg)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("cannot open {}: {error}", path.display()))
}

fn run_picker(program: &str, args: &[&str]) -> Result<String, String> {
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .map_err(|error| format!("{program} is not available: {error}"))?;
    if !output.status.success() {
        return Err(format!("{program} did not return a folder"));
    }
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path.is_empty() {
        return Err(format!("{program} returned an empty folder"));
    }
    Ok(path)
}

pub fn find_zeroclaw(app_data: &Path) -> Option<PathBuf> {
    if app_data.join("installed.json").exists() {
        return None;
    }
    if let Some(path) = std::env::var_os("HUTCH_ZEROCLAW_BIN").map(PathBuf::from)
        && path.exists()
    {
        return Some(path);
    }
    if let Some(path) = std::env::current_exe()
        .ok()
        .and_then(|exe| bundled_engine(&exe))
    {
        return Some(path);
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let cargo = PathBuf::from(home).join(".cargo/bin/zeroclaw");
        if cargo.exists() {
            return Some(cargo);
        }
    }
    let path = std::env::var_os("PATH")?;
    for directory in std::env::split_paths(&path) {
        let candidate = directory.join(if cfg!(windows) {
            "zeroclaw.exe"
        } else {
            "zeroclaw"
        });
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

pub fn engine_env(engine: &Value) -> Vec<(String, String)> {
    let kind = engine
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("other");
    let provider = engine
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("provider");
    let family = match kind {
        "anthropic" => "anthropic",
        "openai" => "openai",
        "openrouter" => "openrouter",
        "ollama" => "ollama",
        "lmstudio" => "lmstudio",
        _ => "custom",
    };
    let alias: String = provider
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect();
    vec![(
        format!("ZEROCLAW_providers__models__{family}__{alias}__max_tokens"),
        "4096".to_string(),
    )]
}

/// The engine an installer carries: ZeroClaw's own pinned release archive
/// (`zeroclaw-<target>.tar.gz` or `.zip`), which no packaging step rewrites,
/// or a loose `zeroclaw` binary in hand-made layouts. The daemon checks it
/// against the pinned hashes before installing. Installers put resources in
/// `<exe dir>/../lib/Hutch/engine/` on Linux (deb, rpm, AppImage),
/// `<exe dir>/engine/` on Windows and `<exe dir>/../Resources/engine/` on macOS.
fn bundled_engine(exe: &Path) -> Option<PathBuf> {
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
