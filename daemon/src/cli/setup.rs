//! `hutch-daemon setup`: the first-run setup routes for a client that runs
//! before the channel is up (the desktop shell's onboarding). Each command calls
//! the same code as `/v1/setup/*`, so the desktop and the TUI connect a
//! provider the same way.

use std::io::Read;
use std::sync::Arc;

use hutch_daemon::setup::{self, SetupError, catalog, options};
use hutch_daemon::store::Store;
use hutch_daemon::subscription::config::Deps;
use hutch_daemon::supervisor::paths;

use super::options::Options;

const HELP: &str = "hutch-daemon setup <command>

Commands:
  options
      Print what first-run setup offers as JSON: the hosted providers an API key
      connects, the local servers, and the plan subscriptions with their state.
  state [--app-data PATH]
      Print the setup state, the same view as GET /v1/setup without the engine.
  connect-key --provider ID [--model ID] [--app-data PATH]
      Read the API key from standard input (never from an argument), store it in
      the OS keychain or secret file, validate plan keys against the plan, read
      live metadata and prices, and run one real test request through the router.
      Prints the outcome as JSON.
  check-key --provider ID [--model ID] [--test] [--app-data PATH]
      Validate the stored provider key against the live provider, optionally
      running one real test request. Prints the result as JSON.
  remove-key --provider ID [--app-data PATH]
      Remove a provider key or plan login and clear the connected marker.";

pub fn run(args: &[String]) -> Result<(), String> {
    let command = args.first().map(String::as_str).unwrap_or("help");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    match command {
        "options" => {
            Options::parse(rest)?;
            println!("{}", options::setup_options());
            Ok(())
        }
        "state" => state(rest),
        "connect-key" => connect_key(rest, &mut std::io::stdin()),
        "check-key" => check_key(rest),
        "remove-key" => remove_key(rest),
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        other => Err(format!("unknown setup command: {other}\n\n{HELP}")),
    }
}

fn state(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let view = setup::state::setup_state(&app_data).map_err(describe)?;
    println!("{view}");
    Ok(())
}

fn connect_key(args: &[String], input: &mut dyn Read) -> Result<(), String> {
    let options = Options::parse(args)?;
    if options.value("key").is_some() {
        return Err("the key is read from standard input, never from --key".to_string());
    }
    let provider = options
        .value("provider")
        .ok_or("--provider is required for setup connect-key")?;
    let profile = catalog::hosted(provider).map_err(describe)?;
    let model = options
        .value("model")
        .filter(|value| !value.trim().is_empty());
    let key = read_key(input)?;
    let app_data = options.app_data()?;
    let store = Arc::new(
        Store::open(paths::transcript_path(&app_data)).map_err(|error| error.to_string())?,
    );
    let deps = Deps::system_for(&app_data);
    let outcome =
        setup::provider::connect_setup_provider(&app_data, &deps, profile, &key, model, store)
            .map_err(|error| setup::redact(&describe(error), &key))?;
    println!("{}", outcome.to_json());
    Ok(())
}

fn check_key(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let provider = options
        .value("provider")
        .ok_or("--provider is required for setup check-key")?;
    let app_data = options.app_data()?;
    let store = Arc::new(
        Store::open(paths::transcript_path(&app_data)).map_err(|error| error.to_string())?,
    );
    let deps = Deps::system_for(&app_data);
    let view = setup::provider::check_provider(
        &app_data,
        store,
        provider,
        options.value("model"),
        options.flag("test"),
        &deps,
    )
    .map_err(describe)?;
    println!("{view}");
    Ok(())
}

fn remove_key(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let provider = options
        .value("provider")
        .ok_or("--provider is required for setup remove-key")?;
    let app_data = options.app_data()?;
    let deps = Deps::system_for(&app_data);
    let view =
        setup::provider::disconnect_provider(&app_data, provider, &deps).map_err(describe)?;
    println!("{view}");
    Ok(())
}

fn read_key(input: &mut dyn Read) -> Result<String, String> {
    let mut text = String::new();
    input
        .take(64 * 1024)
        .read_to_string(&mut text)
        .map_err(|error| format!("cannot read the key from standard input: {error}"))?;
    let key = text.trim_end_matches(['\r', '\n']).to_string();
    if key.trim().is_empty() {
        return Err("invalid_key: pipe the API key on standard input".to_string());
    }
    Ok(key)
}

/// One line a client can show: the stable code, then the message.
fn describe(error: SetupError) -> String {
    format!("{}: {}", error.code, error.message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn a_key_argument_is_refused_before_anything_is_read() {
        let mut input: &[u8] = b"";
        let error = connect_key(
            &strings(&["--provider", "groq", "--key", "sk-visible-in-ps"]),
            &mut input,
        )
        .expect_err("refused");
        assert!(error.contains("standard input"), "{error}");
        assert!(!error.contains("sk-visible-in-ps"), "{error}");
    }

    #[test]
    fn an_unknown_provider_is_named_with_its_code() {
        let mut input: &[u8] = b"secret\n";
        let error =
            connect_key(&strings(&["--provider", "mystery"]), &mut input).expect_err("refused");
        assert!(error.starts_with("unknown_provider:"), "{error}");
        assert!(!error.contains("secret"), "{error}");
    }

    #[test]
    fn an_empty_key_is_refused() {
        let mut input: &[u8] = b"\n";
        let error =
            connect_key(&strings(&["--provider", "groq"]), &mut input).expect_err("refused");
        assert!(error.starts_with("invalid_key:"), "{error}");
    }

    #[test]
    fn the_key_loses_only_its_trailing_newline() {
        let mut input: &[u8] = b"sk-abc 123\r\n";
        assert_eq!(read_key(&mut input).expect("key"), "sk-abc 123");
    }
}
