//! Real-browser timing and footprint measurements (run with --ignored
//! --nocapture against the pinned agent-browser and real Chrome). Prints one
//! line of `PERF key=value` measurements; makes no assertions on timings.

#[path = "page_server_support/mod.rs"]
mod page_server_support;
#[path = "support/mod.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hutch_daemon::computer::Computer;
use hutch_daemon::json::Json;
use hutch_daemon::store::Store;

const PAGE: &str = r#"<html><body><h1>Form</h1>
<label>Name <input id=n></label>
<button>Save</button><div style="height:2000px">Tall</div>
<p>Saved</p></body></html>"#;
const CLK_TCK: f64 = 100.0;

fn env_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set")))
}

fn installed() -> (support::TestDir, PathBuf) {
    let dir = support::TestDir::new("computer-perf");
    let app_data = dir.app_data();
    let workspace = app_data.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let policy = format!(
        r#"{{"policy_version":"1.1.0","workspace":"{}","park_ttl_seconds":60,"barred_classes":["sign"],"allowlists":{{"paths":[],"commands":[],"domains":[{{"id":"local","value":"127.0.0.1","private":true,"include_subdomains":false,"auto_allow":true}}]}},"caps":{{}},"profile_by_bot":{{}}}}"#,
        workspace.display()
    );
    std::fs::create_dir_all(app_data.join("policy")).expect("policy dir");
    std::fs::write(app_data.join("policy/policy.json"), policy).expect("policy");
    hutch_daemon::computer::backend::install(
        &app_data,
        &env_path("HUTCH_AGENT_BROWSER_BIN"),
        &env_path("HUTCH_CHROME_BIN"),
    )
    .expect("install");
    support::write_agent_with_site(&app_data, "alpha", "127.0.0.1");
    (dir, app_data)
}

fn call(computer: &Computer, app_data: &Path, tool: &str, arguments: Json) -> Json {
    computer
        .call("perf-run", "alpha", tool, &arguments, app_data)
        .unwrap_or_else(|failure| panic!("{tool} failed: {failure:?}"))
}

fn snapshot(computer: &Computer, app_data: &Path) -> String {
    call(
        computer,
        app_data,
        "computer_snapshot",
        Json::object(vec![]),
    )
    .get("page")
    .and_then(Json::as_str)
    .unwrap_or_default()
    .to_string()
}

fn reference(page: &str, name: &str) -> String {
    let marker = format!(" \"{name}\" [ref=");
    let start = page
        .find(&marker)
        .map(|at| at + marker.len())
        .unwrap_or_else(|| panic!("no {name} in {page}"));
    page[start..]
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect()
}

fn browser_stats(app_data: &Path) -> (u64, f64) {
    let marker = app_data.to_string_lossy().to_string();
    let mut rss_kb = 0u64;
    let mut ticks = 0.0;
    for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let pid = entry.file_name();
        let pid = pid.to_string_lossy();
        if !pid.chars().all(|ch| ch.is_ascii_digit()) {
            continue;
        }
        let cmdline = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        if !String::from_utf8_lossy(&cmdline).contains(&marker) {
            continue;
        }
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
        if let Some(line) = status.lines().find(|line| line.starts_with("VmRSS:")) {
            rss_kb += line
                .split_whitespace()
                .nth(1)
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0);
        }
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        ticks += cpu_ticks(&stat);
    }
    (rss_kb, ticks)
}

fn cpu_ticks(stat: &str) -> f64 {
    let Some((_, rest)) = stat.rsplit_once(')') else {
        return 0.0;
    };
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let field = |index: usize| {
        fields
            .get(index)
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    field(11) + field(12)
}

fn self_tick() -> f64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    cpu_ticks(&stat)
}

fn self_rss_kb() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    status
        .lines()
        .find(|line| line.starts_with("VmRSS:"))
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .unwrap_or(0)
}

fn percentile(mut values: Vec<f64>, fraction: f64) -> f64 {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let index = ((values.len() as f64 * fraction).ceil() as usize)
        .saturating_sub(1)
        .min(values.len().saturating_sub(1));
    values.get(index).copied().unwrap_or(0.0)
}

fn measure(
    computer: &Computer,
    app_data: &Path,
    tool: &str,
    arguments: Json,
    count: usize,
) -> Vec<f64> {
    let mut samples = Vec::new();
    for _ in 0..count {
        let at = Instant::now();
        call(computer, app_data, tool, arguments.clone());
        samples.push(at.elapsed().as_secs_f64() * 1000.0);
    }
    samples
}

fn idle_stats(app_data: &Path) -> (u64, f64, f64) {
    let (rss_kb, browser_before) = browser_stats(app_data);
    let self_before = self_tick();
    std::thread::sleep(Duration::from_secs(2));
    let (_, browser_after) = browser_stats(app_data);
    let self_after = self_tick();
    let browser_cpu = (browser_after - browser_before) / CLK_TCK / 2.0 * 100.0;
    let self_cpu = (self_after - self_before) / CLK_TCK / 2.0 * 100.0;
    (rss_kb, browser_cpu, self_cpu)
}

fn measure_suite(
    computer: &Computer,
    app_data: &Path,
    name: &str,
) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let snaps = measure(
        computer,
        app_data,
        "computer_snapshot",
        Json::object(vec![]),
        15,
    );
    let fill_args = Json::object(vec![
        ("ref", Json::string(name)),
        ("text", Json::string("x")),
    ]);
    let fills = measure(computer, app_data, "computer_fill", fill_args, 10);
    let scrolls = measure(
        computer,
        app_data,
        "computer_scroll",
        Json::object(vec![("direction", Json::string("down"))]),
        10,
    );
    (snaps, fills, scrolls)
}

fn cleanup(computer: Computer, app_data: &Path) -> f64 {
    let at = Instant::now();
    let _ = computer.stop("alpha");
    drop(computer);
    while browser_stats(app_data).0 != 0 && at.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(50));
    }
    at.elapsed().as_secs_f64() * 1000.0
}

#[test]
#[ignore = "needs HUTCH_AGENT_BROWSER_BIN and HUTCH_CHROME_BIN"]
fn measure_real_browser_latency_footprint_and_cleanup() {
    let (_dir, app_data) = installed();
    let store = Arc::new(Store::open(app_data.join("transcript.db")).expect("store"));
    let computer = Computer::new(app_data.clone(), store);
    let server = page_server_support::PageServer::start(PAGE);
    let started = Instant::now();
    call(
        &computer,
        &app_data,
        "computer_open",
        Json::object(vec![("url", Json::string(server.url()))]),
    );
    let cold_open_ms = started.elapsed().as_secs_f64() * 1000.0;
    let snap_at = Instant::now();
    let first = snapshot(&computer, &app_data);
    let first_snapshot_ms = snap_at.elapsed().as_secs_f64() * 1000.0;
    let name = reference(&first, "Name");
    let (snaps, fills, scrolls) = measure_suite(&computer, &app_data, &name);
    let save = reference(&snapshot(&computer, &app_data), "Save");
    let click_at = Instant::now();
    call(
        &computer,
        &app_data,
        "computer_click",
        Json::object(vec![("ref", Json::string(save))]),
    );
    let click_ms = click_at.elapsed().as_secs_f64() * 1_000.0;
    let (rss_kb, browser_idle, self_idle) = idle_stats(&app_data);
    let cleanup_ms = cleanup(computer, &app_data);
    println!(
        "PERF cold_open_ms={cold_open_ms:.1} first_snapshot_ms={first_snapshot_ms:.1} snapshot_p50_ms={:.1} snapshot_p95_ms={:.1} fill_p50_ms={:.1} scroll_p50_ms={:.1} click_ms={click_ms:.1} browser_rss_mb={:.1} daemon_rss_mb={:.1} browser_idle_cpu_pct={browser_idle:.2} daemon_idle_cpu_pct={self_idle:.2} cleanup_ms={cleanup_ms:.1}",
        percentile(snaps.clone(), 0.5),
        percentile(snaps, 0.95),
        percentile(fills, 0.5),
        percentile(scrolls, 0.5),
        rss_kb as f64 / 1024.0,
        self_rss_kb() as f64 / 1024.0
    );
}
