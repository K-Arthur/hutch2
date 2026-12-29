use std::path::Path;

use hutch_daemon::computer::backend;

use super::options::Options;

const HELP: &str = "hutch-daemon computer install --source PATH --chrome PATH [--app-data PATH]
  Copy the pinned agent-browser into Hutch's data folder after checking its SHA-256,
  and record Chrome's path and SHA-256. Both are checked again every time a browser starts.
hutch-daemon computer status [--app-data PATH]
  Say whether browser use is installed and still matches what was installed.";

pub fn run(args: &[String]) -> Result<(), String> {
    let verb = args.first().map(String::as_str).unwrap_or("help");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    match verb {
        "install" => install(rest),
        "status" => status(rest),
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        other => Err(format!("unknown computer command: {other}\n\n{HELP}")),
    }
}

fn install(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let source = options.value("source").ok_or("--source is required")?;
    let chrome = options.value("chrome").ok_or("--chrome is required")?;
    let installed = backend::install(&app_data, Path::new(source), Path::new(chrome))?;
    let pin = backend::pin()?;
    println!(
        "browser use installed: agent-browser {} ({}) at {}; Chrome at {} (sha256 {})",
        pin.version,
        pin.platform,
        installed.agent_browser.display(),
        installed.chrome.display(),
        installed.chrome_sha256
    );
    Ok(())
}

fn status(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let installed = backend::load(&app_data)?;
    println!(
        "browser use ready: agent-browser at {}, Chrome at {}",
        installed.agent_browser.display(),
        installed.chrome.display()
    );
    Ok(())
}
