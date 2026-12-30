use std::env;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crossterm::cursor::{Hide, Show};
use crossterm::event::{
    self, DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
    EnableFocusChange, EnableMouseCapture, Event,
};
use crossterm::execute;
use crossterm::terminal::{
    self, DisableLineWrap, EnableLineWrap, EnterAlternateScreen, LeaveAlternateScreen,
    disable_raw_mode, enable_raw_mode,
};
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
    app.load_theme_preference();
    app.load_tabs_preference();
    app.choose_initial_screen();
    if let Some(connected) = &client {
        let worker_tx = worker::spawn_worker(connected.clone(), input_tx);
        app.worker_tx = Some(worker_tx.clone());
        let _ = worker_tx.send(WorkerCommand::RefreshAll);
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
        Screen::Computer => app.open_computer(),
        Screen::ComputerLive => app.open_computer_live(),
        Screen::Conversations => app.open_conversations(),
        Screen::BotPackages => app.open_packages(),
        other => {
            app.screen = other;
            app.focus = Focus::Composer;
        }
    }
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
    println!("         settings, providers, themes, computer, conversations, packages");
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
    println!("  HUTCH_SCREEN_READER=1|0    Auto screen-reader fallback for the TUI (1/0)");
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
                    "computer" => Some(Screen::Computer),
                    "computer-live" => Some(Screen::ComputerLive),
                    "conversations" => Some(Screen::Conversations),
                    "packages" => Some(Screen::BotPackages),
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
                    if tx.send(AppEvent::Input(InputEvent::Key(key))).is_err() {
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
                Ok(Event::FocusGained) => {
                    if tx.send(AppEvent::FocusGained).is_err() {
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
            EnableFocusChange,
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
            DisableFocusChange,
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
