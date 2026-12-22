//! `hutch-accounts serve --config PATH`.

use std::path::PathBuf;

use hutch_accounts::serve;
use hutch_accounts::server::Config;

fn main() {
    if let Err(message) = run() {
        eprintln!("hutch-accounts: {message}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = parse_args(&args)?;
    let config = Config::load(&path)?;
    let (server, _service) = serve(config)?;
    println!(
        "{{\"event\":\"listening\",\"port\":{}}}",
        server.addr().port()
    );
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
            let env = std::env::var("HUTCH_ACCOUNTS_CONFIG")
                .map_err(|_| "usage: hutch-accounts serve --config PATH".to_string())?;
            Ok(PathBuf::from(env))
        }
    }
}
