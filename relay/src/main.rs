//! `hutch-relay serve --config PATH` (or `HUTCH_RELAY_CONFIG`).

use std::path::PathBuf;
use std::sync::Arc;

use hutch_relay::client::SystemHttp;
use hutch_relay::jwt::OpenSslRsaSigner;
use hutch_relay::server::RelayState;
use hutch_relay::{Config, serve};

fn main() {
    if let Err(message) = run() {
        eprintln!("hutch-relay: {message}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let config_path = parse_args(&args)?;
    let config = Config::load(&config_path)?;
    let listen = config.listen.clone();
    let state = Arc::new(RelayState::new(
        config,
        Arc::new(SystemHttp),
        Arc::new(OpenSslRsaSigner),
    )?);
    let handler = Arc::new(move |request: &hutch_relay::Request| state.handle(request));
    let server = serve(&listen, handler)?;
    println!("hutch-relay listening on {}", server.addr());
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}

fn parse_args(args: &[String]) -> Result<PathBuf, String> {
    match args {
        [command, flag, path] if command == "serve" && flag == "--config" => {
            Ok(PathBuf::from(path))
        }
        _ => {
            let env = std::env::var("HUTCH_RELAY_CONFIG")
                .map_err(|_| "usage: hutch-relay serve --config PATH".to_string())?;
            Ok(PathBuf::from(env))
        }
    }
}
