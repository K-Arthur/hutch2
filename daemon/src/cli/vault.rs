//! `hutch-daemon vault`: operator commands for the encrypted Vault store.

use std::path::PathBuf;

use hutch_daemon::json::Json;
use hutch_daemon::vault::{Principal, Vault};

use super::options::Options;

const HELP: &str = "hutch-daemon vault <command>

Commands:
  status [--app-data PATH] [--json]
      Show key source, active key id, record counts and audit status. Never
      prints key material or secret values.
  list [--app-data PATH] [--json]
      List Vault record metadata (no values or envelopes).
  verify [--app-data PATH] [--json]
      Decrypt and authenticate every record; reports counts and key id.
  audit [--app-data PATH] [--json]
      Print the HMAC-chained audit log after verifying it.
  init (--key-file PATH | --keychain) [--app-data PATH]
      Generate a master key and install it in an explicit key source. The key
      file must be outside the app-data folder and is written 0600. The hex key
      is never printed.
  rotate [--app-data PATH] [--json]
      Rewrap every record's data key and re-MAC the audit chain under the
      active key from HUTCH_VAULT_MASTER_KEY / HUTCH_VAULT_KEY_FILE / keychain.
      Keep previous keys in HUTCH_VAULT_PREVIOUS_MASTER_KEYS or the key-ring
      file until this succeeds.
  help
      Show this help.";

pub fn run(args: &[String]) -> Result<(), String> {
    let command = args.first().map(String::as_str).unwrap_or("help");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    match command {
        "status" => print_vault(rest, |vault| vault.status()),
        "list" => list(rest),
        "verify" => print_vault(rest, |vault| vault.verify(&Principal::User)),
        "audit" => print_vault(rest, |vault| vault.audit_view(&Principal::User)),
        "rotate" => print_vault(rest, |vault| vault.rewrap(&Principal::User)),
        "init" => init(rest),
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        other => Err(format!("unknown vault command: {other}\n\n{HELP}")),
    }
}

fn open(args: &[String]) -> Result<(Vault, Options), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let vault =
        Vault::open(&app_data).map_err(|error| format!("vault {}: {error}", error.code()))?;
    Ok((vault, options))
}

fn print_vault(
    args: &[String],
    run: impl FnOnce(&Vault) -> Result<Json, hutch_daemon::vault::VaultError>,
) -> Result<(), String> {
    let (vault, _options) = open(args)?;
    let value = run(&vault).map_err(|error| format!("vault {}: {error}", error.code()))?;
    println!("{value}");
    Ok(())
}

fn list(args: &[String]) -> Result<(), String> {
    let (vault, _options) = open(args)?;
    let records = vault
        .list(&Principal::User)
        .map_err(|error| format!("vault {}: {error}", error.code()))?;
    println!("{}", Json::array(records));
    Ok(())
}

fn init(args: &[String]) -> Result<(), String> {
    let (vault, options) = open(args)?;
    let key_file = options.value("key-file");
    let keychain = options.flag("keychain");
    let report = match (key_file, keychain) {
        (Some(path), false) => vault.init_key_file(&PathBuf::from(path)),
        (None, true) => vault.init_keychain(),
        (Some(_), true) => return Err("choose either --key-file or --keychain".to_string()),
        (None, false) => {
            return Err("init needs --key-file PATH or --keychain".to_string());
        }
    }
    .map_err(|error| format!("vault {}: {error}", error.code()))?;
    println!("{report}");
    Ok(())
}
