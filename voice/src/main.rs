use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use hutch_voice::ENGINE_VERSION;
use hutch_voice::audio::{AudioIo, list_devices};
use hutch_voice::host::run_stdio;
use hutch_voice::models::{self, ProgressEvent};
use hutch_voice::synthetic::SyntheticAudioIo;

#[derive(Default)]
struct Args {
    app_data: Option<PathBuf>,
    synthetic: bool,
    list_devices: bool,
    install_model: Option<String>,
    source: Option<PathBuf>,
    version: bool,
    help: bool,
}

fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1).collect()) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("hutch-voice: {message}");
            return ExitCode::FAILURE;
        }
    };
    if args.help {
        print_help();
        return ExitCode::SUCCESS;
    }
    if args.version {
        println!("hutch-voice {ENGINE_VERSION}");
        return ExitCode::SUCCESS;
    }
    let synthetic = args.synthetic || env_flag("HUTCH_VOICE_SYNTHETIC");
    if args.list_devices {
        return list_devices_command(synthetic);
    }
    if let Some(id) = &args.install_model {
        return install_command(&args, id);
    }
    let Some(app_data) = resolve_app_data(&args) else {
        eprintln!("hutch-voice: --app-data or HUTCH_APP_DATA is required");
        return ExitCode::FAILURE;
    };
    match run_stdio(app_data, synthetic) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("hutch-voice: {error}");
            ExitCode::FAILURE
        }
    }
}

fn parse_args(args: Vec<String>) -> Result<Args, String> {
    let mut parsed = Args::default();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--app-data" => {
                index += 1;
                let value = args.get(index).ok_or("--app-data needs a value")?;
                parsed.app_data = Some(PathBuf::from(value));
            }
            "--synthetic" => parsed.synthetic = true,
            "--list-devices" => parsed.list_devices = true,
            "--install-model" => {
                index += 1;
                let value = args.get(index).ok_or("--install-model needs a model id")?;
                parsed.install_model = Some(value.clone());
            }
            "--source" => {
                index += 1;
                let value = args.get(index).ok_or("--source needs a path")?;
                parsed.source = Some(PathBuf::from(value));
            }
            "--version" | "-V" => parsed.version = true,
            "--help" | "-h" => parsed.help = true,
            other => return Err(format!("unknown argument {other}")),
        }
        index += 1;
    }
    Ok(parsed)
}

fn resolve_app_data(args: &Args) -> Option<PathBuf> {
    args.app_data
        .clone()
        .or_else(|| std::env::var_os("HUTCH_APP_DATA").map(PathBuf::from))
}

fn env_flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|value| value == "1" || value == "true")
}

fn print_help() {
    println!(
        "hutch-voice {ENGINE_VERSION}\n\
         Local voice host supervised by hutch-daemon (stdio JSONL).\n\
         Usage: hutch-voice --app-data <dir> [--synthetic]\n\
         \x20       hutch-voice --list-devices [--synthetic]\n\
         \x20       hutch-voice --install-model <id> --app-data <dir> [--source <archive>]"
    );
}

fn list_devices_command(synthetic: bool) -> ExitCode {
    let result = if synthetic {
        SyntheticAudioIo::new().list_devices()
    } else {
        list_devices()
    };
    match result {
        Ok(devices) => {
            print_json(&devices);
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("hutch-voice: {}: {}", error.code, error.message);
            let _ = writeln!(
                std::io::stdout(),
                "{}",
                serde_json::json!({"error": {"code": error.code, "message": error.message}})
            );
            ExitCode::FAILURE
        }
    }
}

fn install_command(args: &Args, id: &str) -> ExitCode {
    let Some(app_data) = resolve_app_data(args) else {
        eprintln!("hutch-voice: --app-data or HUTCH_APP_DATA is required");
        return ExitCode::FAILURE;
    };
    let mut emit = |event: ProgressEvent| print_json(&event);
    match models::install_model(&app_data, id, args.source.as_deref(), &mut emit) {
        Ok(status) => {
            let _ = writeln!(
                std::io::stdout(),
                "{}",
                serde_json::json!({
                    "event": "model_installed",
                    "model_id": status.id,
                    "installed": status.installed,
                })
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("hutch-voice: {}: {}", error.code, error.message);
            ExitCode::FAILURE
        }
    }
}

fn print_json<T: serde::Serialize>(value: &T) {
    if let Ok(line) = serde_json::to_string(value) {
        let mut stdout = std::io::stdout().lock();
        let _ = writeln!(stdout, "{line}");
        let _ = stdout.flush();
    }
}
