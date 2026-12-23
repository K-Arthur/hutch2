use std::env;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crossterm::cursor::{Hide, Show};
use crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event, KeyEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    self, DisableLineWrap, EnableLineWrap, EnterAlternateScreen, LeaveAlternateScreen,
    disable_raw_mode, enable_raw_mode,
};
use hutch_tui::api;
use hutch_tui::api_work;
use hutch_tui::app::{App, Focus, Screen};
use hutch_tui::channel::DaemonClient;
use hutch_tui::events::{AppEvent, InputEvent, WorkerCommand};
use hutch_tui::service::{self, ServiceHandle};
use hutch_tui::theme::detect_color;
use hutch_tui::work::motion::detect_reduced_motion;
use hutch_tui::worker;

mod run_loop;

fn main() {
    match run() {
        Ok(()) => {}
        Err(error) => {
            eprintln!("hutch-tui: {error}");
            std::process::exit(1);
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if print_info_flag(&args) {
        return Ok(());
    }
    let log = TimingLog::new();
    log.mark("start");
    let (input_tx, rx) = mpsc::channel::<AppEvent>();
    let (mut app, client, mut service) = prepare(&args, &log, input_tx.clone());
    let guard = TerminalGuard::enter()?;
    spawn_input_thread(input_tx);
    let (mut width, mut height) = terminal::size()
        .map(|(w, h)| (usize::from(w), usize::from(h)))
        .unwrap_or((120, 40));
    app.set_viewport(width, height);
    let mut previous = run_loop::force_full(width, height);
    let mut out = io::stdout();
    run_loop::render_once(&mut app, &mut previous, &mut out, width, height, true)?;
    log.mark("first_frame");
    run_loop::event_loop(
        &mut app,
        rx,
        &mut previous,
        &mut out,
        &mut width,
        &mut height,
    )?;
    drop(guard);
    if let Some(worker_tx) = app.worker_tx.take() {
        let _ = worker_tx.send(WorkerCommand::Stop);
    }
    if let (Some(mut handle), Some(connected)) = (service.take(), client.as_ref()) {
        handle.shutdown(connected);
    }
    log.mark("exit");
    Ok(())
}

fn prepare(
    args: &[String],
    log: &TimingLog,
    input_tx: Sender<AppEvent>,
) -> (App, Option<DaemonClient>, Option<ServiceHandle>) {
    let (app_data, screen_override) = parse_args(args);
    let mut app = App::new(unicode_ok());
    app.set_color(detect_color());
    app.set_app_data(app_data.clone());
    app.set_reduced_motion(detect_reduced_motion());
    let mut service = None;
    let mut client = None;
    match ServiceHandle::connect(&app_data) {
        Ok((connected, handle)) => {
            client = Some(connected);
            service = Some(handle);
        }
        Err(problem) => {
            app.channel_connected = false;
            app.channel_error = Some(problem.text());
        }
    }
    log.mark("channel_connect");
    if let Some(connected) = &client {
        prefetch(connected, &mut app);
    }
    app.load_theme_preference();
    app.load_tabs_preference();
    app.choose_initial_screen();
    if let Some(connected) = &client {
        let worker_tx = worker::spawn_worker(connected.clone(), input_tx);
        if let Some(run) = app.current_run.as_ref().filter(|run| !run.terminal) {
            let after = app
                .records
                .iter()
                .filter_map(|record| record.get("run_seq").and_then(|value| value.as_u64()))
                .max()
                .unwrap_or(0) as u32;
            let _ = worker_tx.send(WorkerCommand::Subscribe {
                run_id: run.id.clone(),
                after,
            });
        }
        app.worker_tx = Some(worker_tx);
    }
    if let Some(screen) = screen_override {
        apply_screen_override(&mut app, screen);
    }
    log.mark("worker_started");
    (app, client, service)
}

fn apply_screen_override(app: &mut App, screen: Screen) {
    match screen {
        Screen::Feed => app.open_feed(),
        Screen::Routines => app.open_routines(),
        Screen::Files => app.open_files(),
        Screen::Settings => app.open_settings(),
        Screen::Providers => app.open_providers(),
        Screen::Themes => app.open_themes(),
        other => {
            app.screen = other;
            app.focus = Focus::Composer;
        }
    }
}

fn prefetch(client: &DaemonClient, app: &mut App) {
    match api::fetch_status(client) {
        Ok(status) => app.update(AppEvent::Status(Ok(status))),
        Err(problem) => app.update(AppEvent::Status(Err(problem))),
    }
    if !app.channel_connected {
        return;
    }
    app.update(AppEvent::DefaultBot(api::fetch_default_bot(client)));
    app.update(AppEvent::Bots(api::fetch_bots(client)));
    app.update(AppEvent::Providers(api::fetch_providers(client)));
    let caps = api::fetch_caps(client);
    let caps_snapshot = caps.as_ref().ok().cloned();
    app.update(AppEvent::Caps(caps));
    let approvals = api_work::fetch_approvals(client);
    let approval_runs: Vec<String> = approvals
        .as_ref()
        .ok()
        .map(|list| {
            list.iter()
                .map(|approval| approval.run_id.clone())
                .collect()
        })
        .unwrap_or_default();
    app.update(AppEvent::Approvals(approvals));
    app.update(AppEvent::Rules(api_work::fetch_rules(client)));
    let runs = api::fetch_runs(client, 200);
    let runs_snapshot = runs.as_ref().ok().cloned();
    app.update(AppEvent::Runs(runs));
    if let Some(runs) = runs_snapshot {
        if let Some(run) = worker::latest_main_run(&runs) {
            app.update(AppEvent::Detail(api::fetch_detail(client, &run.id)));
        }
        let mut ids: Vec<String> = approval_runs;
        let today = api::today_utc();
        for run in runs.iter().filter(|run| api::is_today(run, &today)) {
            ids.push(run.id.clone());
        }
        for run in runs.iter().take(8) {
            ids.push(run.id.clone());
        }
        ids.sort();
        ids.dedup();
        let details = ids
            .into_iter()
            .map(|run_id| {
                let result = api::fetch_detail(client, &run_id);
                (run_id, result)
            })
            .collect();
        app.update(AppEvent::Details(details));
        app.update(AppEvent::Spend(api::fetch_spend(
            client,
            &runs,
            caps_snapshot.as_ref(),
        )));
    }
    app.notice = None;
}

fn print_info_flag(args: &[String]) -> bool {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print_help();
        return true;
    }
    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("hutch-tui {}", env!("CARGO_PKG_VERSION"));
        return true;
    }
    false
}

fn print_help() {
    println!("Hutch terminal client");
    println!();
    println!("  hutch-tui [--app-data PATH] [--screen SCREEN]");
    println!("  hutch-tui --version | --help");
    println!();
    println!("Screens: start, first-run, chat, activity, feed, routines, files,");
    println!("         settings, providers, themes");
    println!();
    println!("Channel: the TUI starts hutch-daemon serve --port 0 and attaches on");
    println!("         loopback HTTP; HUTCH_DAEMON_URL + HUTCH_CHANNEL_TOKEN attach");
    println!("         to an already running service instead.");
    println!();
    println!("Environment:");
    println!("  HUTCH_APP_DATA             app-data folder (default XDG_DATA_HOME/hutch)");
    println!("  HUTCH_DAEMON_URL           attach to an already running daemon URL");
    println!("  HUTCH_CHANNEL_TOKEN        bearer token for HUTCH_DAEMON_URL");
    println!("  HUTCH_DAEMON_BIN           path to hutch-daemon");
    println!("  HUTCH_ZEROCLAW_BIN         path to the pinned ZeroClaw binary");
    println!("  HUTCH_CREDENTIAL_STORE=file  store secrets in app-data/secrets/credentials.json");
    println!("  HUTCH_KEYCHAIN_SERVICE     keychain service name (default hutch)");
    println!("  HUTCH_TUI_ASCII=1          use the ASCII glyph fallback");
    println!("  HUTCH_TUI_NO_MOUSE=1       disable mouse capture");
    println!("  HUTCH_TUI_REDUCED_MOTION   force reduced motion (1/0)");
    println!("  HUTCH_TUI_TIMING_LOG=FILE  append frame timing marks");
}

fn parse_args(args: &[String]) -> (PathBuf, Option<Screen>) {
    let mut app_data = service::default_app_data();
    let mut screen = None;
    let mut index = 0usize;
    while index < args.len() {
        match args[index].as_str() {
            "--app-data" if index + 1 < args.len() => {
                app_data = PathBuf::from(&args[index + 1]);
                index += 2;
            }
            "--screen" if index + 1 < args.len() => {
                screen = match args[index + 1].as_str() {
                    "chat" => Some(Screen::Chat),
                    "first-run" => Some(Screen::FirstRun),
                    "start" => Some(Screen::Start),
                    "activity" => Some(Screen::Activity),
                    "feed" => Some(Screen::Feed),
                    "routines" => Some(Screen::Routines),
                    "files" => Some(Screen::Files),
                    "settings" => Some(Screen::Settings),
                    "providers" => Some(Screen::Providers),
                    "themes" => Some(Screen::Themes),
                    _ => screen,
                };
                index += 2;
            }
            _ => index += 1,
        }
    }
    (app_data, screen)
}

fn unicode_ok() -> bool {
    if env::var("HUTCH_TUI_ASCII").is_ok_and(|value| value == "1") {
        return false;
    }
    for name in ["LC_ALL", "LC_CTYPE", "LANG"] {
        if let Ok(value) = env::var(name)
            && !value.is_empty()
        {
            return !(value == "C" || value == "POSIX" || value.starts_with("C."));
        }
    }
    true
}

fn spawn_input_thread(tx: Sender<AppEvent>) {
    thread::spawn(move || {
        loop {
            match event::read() {
                Ok(Event::Key(key)) => {
                    if key.kind != KeyEventKind::Release
                        && tx.send(AppEvent::Input(InputEvent::Key(key))).is_err()
                    {
                        break;
                    }
                }
                Ok(Event::Paste(text)) => {
                    if tx.send(AppEvent::Input(InputEvent::Paste(text))).is_err() {
                        break;
                    }
                }
                Ok(Event::Resize(_, _)) => {
                    if tx.send(AppEvent::Input(InputEvent::Resize(0, 0))).is_err() {
                        break;
                    }
                }
                Ok(Event::Mouse(mouse)) => {
                    if tx.send(AppEvent::Input(InputEvent::Mouse(mouse))).is_err() {
                        break;
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    });
}

struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> Result<Self, String> {
        enable_raw_mode().map_err(|error| error.to_string())?;
        let mut out = io::stdout();
        execute!(
            out,
            EnterAlternateScreen,
            EnableBracketedPaste,
            Hide,
            DisableLineWrap
        )
        .map_err(|error| error.to_string())?;
        if env::var("HUTCH_TUI_NO_MOUSE").as_deref() != Ok("1") {
            let _ = execute!(out, EnableMouseCapture);
        }
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let mut out = io::stdout();
        if env::var("HUTCH_TUI_NO_MOUSE").as_deref() != Ok("1") {
            let _ = execute!(out, DisableMouseCapture);
        }
        let _ = execute!(
            out,
            Show,
            DisableBracketedPaste,
            EnableLineWrap,
            LeaveAlternateScreen
        );
        let _ = disable_raw_mode();
        let _ = out.flush();
    }
}

struct TimingLog {
    path: Option<PathBuf>,
    start: Instant,
}

impl TimingLog {
    fn new() -> Self {
        let path = env::var_os("HUTCH_TUI_TIMING_LOG")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        Self {
            path,
            start: Instant::now(),
        }
    }

    fn mark(&self, name: &str) {
        if let Some(path) = &self.path
            && let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path)
        {
            let millis = self.start.elapsed().as_secs_f64() * 1000.0;
            let epoch = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_millis())
                .unwrap_or(0);
            let _ = writeln!(file, "{name} {millis:.3} ms at={epoch}");
        }
    }
}
