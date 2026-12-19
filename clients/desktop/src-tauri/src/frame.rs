use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::AppHandle;

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis())
        .unwrap_or(0)
}

pub fn log(message: &str) {
    let line = format!("{} {}\n", now_ms(), message);
    print!("{line}");
    let _ = std::io::stdout().flush();
    if let Ok(path) = std::env::var("HUTCH_SHELL_LOG")
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    {
        let _ = file.write_all(line.as_bytes());
    }
}

pub fn stage(name: &str, at: f64) {
    log(&format!(
        "stage name={} at={} received={}",
        name,
        at.round() as u128,
        now_ms()
    ));
}

pub fn received_first_frame(app: &AppHandle, at: f64) {
    log(&format!(
        "first_frame at={} received={}",
        at.round() as u128,
        now_ms()
    ));
    if let Ok(value) = std::env::var("HUTCH_SHELL_EXIT_AFTER_FRAME_MS")
        && let Ok(millis) = value.parse::<u64>()
    {
        let handle = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(millis));
            handle.exit(0);
        });
    }
}
