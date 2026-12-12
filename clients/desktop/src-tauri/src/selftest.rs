use serde_json::{Value, json};
use tauri::AppHandle;

pub fn report(app: &AppHandle, name: &str, passed: bool, steps: Vec<String>, details: Value) {
    let value = json!({
        "selftest": name,
        "passed": passed,
        "steps": steps,
        "details": details,
    });
    println!("{value}");
    let code = if passed { 0 } else { 1 };
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        handle.exit(code);
    });
}
