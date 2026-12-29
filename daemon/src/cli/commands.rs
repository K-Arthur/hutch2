use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use hutch_daemon::json::{self, Json};
use hutch_daemon::supervisor::{
    InstalledRecord, Pin, Supervisor, SupervisorConfig, UpdateReceipt, install_binary, paths,
};

use super::options::Options;

pub fn install(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    if options.flag("release") {
        return install_release(&options);
    }
    let source = options
        .value("source")
        .ok_or("--source or --release is required for install")?;
    let pin = options.pin()?;
    let app_data = options.app_data()?;
    let (binary, unpacked) = hutch_daemon::supervisor::release::binary_from_source(
        Path::new(source),
        &app_data.join("bin"),
    )?;
    let record = install_binary(&app_data, &binary, &pin).map_err(|error| error.to_string());
    if let Some(dir) = unpacked {
        let _ = std::fs::remove_dir_all(dir);
    }
    print_value(options.flag("json"), &record_json(&record?));
    Ok(())
}

/// Downloads ZeroClaw's official release for this target, checks the archive
/// and the binary against the pins compiled into Hutch, and installs it.
fn install_release(options: &Options) -> Result<(), String> {
    use hutch_daemon::supervisor::release;
    let asset = release::host_asset().ok_or_else(|| {
        format!(
            "ZeroClaw publishes no release for {}; install a source build with --source",
            release::host_target()
        )
    })?;
    let app_data = options.app_data()?;
    let work = app_data.join("bin");
    let binary = release::fetch(asset, &work)?;
    let pin = hutch_daemon::supervisor::Pin::release(asset);
    let result = install_binary(&app_data, &binary, &pin).map_err(|error| error.to_string());
    if let Some(dir) = binary.parent() {
        let _ = std::fs::remove_dir_all(dir);
    }
    print_value(options.flag("json"), &record_json(&result?));
    Ok(())
}

pub fn update(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let source = options
        .value("source")
        .ok_or("--source is required for update")?;
    let pin = options.pin()?;
    let app_data = options.app_data()?;
    let _instance = hutch_daemon::instance::claim(&app_data, hutch_daemon::instance::Role::Update)?;
    // A daemon from a build that predates the lock holds no lock but did record
    // its pid, and its engine must not be replaced underneath it.
    if let Some(pid) = live_daemon_pid(&app_data) {
        return Err(format!(
            "a supervised daemon is already running as pid {pid}; update through its supervisor"
        ));
    }
    let mut config = SupervisorConfig::new(app_data);
    config.pin = pin.clone();
    let mut supervisor = Supervisor::new(config).map_err(|error| error.to_string())?;
    let receipt = supervisor
        .update(Path::new(source), &pin)
        .map_err(|error| error.to_string())?;
    print_value(options.flag("json"), &receipt_json(&receipt));
    Ok(())
}

pub fn status(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let path = paths::state_path(&app_data);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let value = Json::object(vec![
                ("intended", Json::string("stopped")),
                ("daemon", Json::string("stopped")),
                ("pid", Json::Null),
            ]);
            print_value(options.flag("json"), &value);
            return Ok(());
        }
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    let value = json::parse(&text).map_err(|error| format!("invalid state file: {error}"))?;
    if options.flag("json") {
        println!("{value}");
        return Ok(());
    }
    let daemon = value
        .get("daemon")
        .and_then(Json::as_str)
        .unwrap_or("unknown");
    let intended = value
        .get("intended")
        .and_then(Json::as_str)
        .unwrap_or("unknown");
    let pid = value.get("pid").and_then(Json::as_u32);
    println!(
        "daemon={daemon} intended={intended} pid={}",
        format_pid(pid)
    );
    if let Some(failure) = value.get("failure")
        && let Some(message) = failure.get("message").and_then(Json::as_str)
    {
        println!("failure={message}");
    }
    if let Some(error) = value.get("state_error").and_then(Json::as_str) {
        println!("state_error={error}");
    }
    if let Some(pid) = pid
        && !pid_alive(pid)
    {
        eprintln!("stale state: recorded pid {pid} is not running");
    }
    Ok(())
}

pub fn logs(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let lines = options.u64("lines", 40)? as usize;
    let path = state_log_path(&app_data).unwrap_or_else(|| paths::log_path(&app_data));
    for line in tail(&path, lines) {
        println!("{line}");
    }
    Ok(())
}

fn state_log_path(app_data: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(paths::state_path(app_data)).ok()?;
    let value = json::parse(&text).ok()?;
    let path = value.get("log_path").and_then(Json::as_str)?;
    Some(PathBuf::from(path))
}

fn live_daemon_pid(app_data: &Path) -> Option<u32> {
    let text = std::fs::read_to_string(paths::state_path(app_data)).ok()?;
    let value = json::parse(&text).ok()?;
    let pid = value.get("pid").and_then(Json::as_u32)?;
    if pid_alive(pid) { Some(pid) } else { None }
}

#[cfg(target_os = "linux")]
fn pid_alive(pid: u32) -> bool {
    PathBuf::from(format!("/proc/{pid}")).exists()
}

#[cfg(not(target_os = "linux"))]
fn pid_alive(_pid: u32) -> bool {
    true
}

fn tail(path: &Path, lines: usize) -> Vec<String> {
    if lines == 0 {
        return Vec::new();
    }
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) => {
            eprintln!("cannot read {}: {error}", path.display());
            return Vec::new();
        }
    };
    let length = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    let start = length.saturating_sub(16 * 1024);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut buffer = Vec::new();
    if file.read_to_end(&mut buffer).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&buffer);
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(lines);
    all[start..].iter().map(|line| line.to_string()).collect()
}

fn format_pid(pid: Option<u32>) -> String {
    match pid {
        Some(pid) => pid.to_string(),
        None => "-".to_string(),
    }
}

fn print_value(json: bool, value: &Json) {
    if json {
        println!("{value}");
        return;
    }
    let mut parts = Vec::new();
    if let Some(entries) = value.as_object() {
        for (key, item) in entries {
            match item {
                Json::Object(_) => parts.push(format!("{key}={item}")),
                Json::Array(_) => parts.push(format!("{key}={item}")),
                Json::String(text) => parts.push(format!("{key}={text}")),
                Json::Null => {}
                other => parts.push(format!("{key}={other}")),
            }
        }
    }
    println!("{}", parts.join(" "));
}

fn record_json(record: &InstalledRecord) -> Json {
    Json::object(vec![
        ("active", pin_json(&record.active)),
        (
            "previous",
            record.previous.as_ref().map(pin_json).unwrap_or(Json::Null),
        ),
        (
            "active_path",
            Json::string(record.active_path.to_string_lossy()),
        ),
        (
            "previous_path",
            Json::from(
                record
                    .previous_path
                    .as_ref()
                    .map(|path| path.to_string_lossy().to_string()),
            ),
        ),
        ("installed_at", Json::string(&record.installed_at)),
        ("version_output", Json::from(record.version_output.clone())),
    ])
}

fn receipt_json(receipt: &UpdateReceipt) -> Json {
    Json::object(vec![
        ("active", pin_json(&receipt.active)),
        (
            "previous",
            receipt
                .previous
                .as_ref()
                .map(pin_json)
                .unwrap_or(Json::Null),
        ),
        ("rolled_back", Json::from(receipt.rolled_back)),
        ("reason", Json::from(receipt.reason.clone())),
        ("ready_latency_ms", Json::from(receipt.ready_latency_ms)),
        ("follow_up", Json::string(&receipt.follow_up)),
    ])
}

fn pin_json(pin: &Pin) -> Json {
    Json::object(vec![
        ("version", Json::string(&pin.version)),
        ("commit", Json::string(&pin.commit)),
        ("size", Json::from(pin.size)),
        ("sha256", Json::string(&pin.sha256)),
    ])
}
