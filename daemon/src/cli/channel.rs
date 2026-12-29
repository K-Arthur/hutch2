use hutch_daemon::channels::{
    self, EmailSettings, TelegramSettings, clear_credential, load_config, save_config,
};

use super::options::Options;

const HELP: &str = "hutch-daemon channel <command>

Commands:
  status [--app-data PATH] [--json]
      Show configured channel surfaces (secrets are never printed).
  pair telegram <numeric-user-id> [chat-id] [--app-data PATH]
      Set the single paired Telegram user ID (and optional authorized chat).
  pair email <address> [--app-data PATH]
      Set the paired email address on an existing email config.
  add telegram --paired-user-id ID --chat-id ID [--approval-alerts true|false]
        [--api-base-url URL] [--credential-ref REF]
        [--poll-timeout-secs N] [--app-data PATH]
      Configure the local Telegram Bot API adapter (token lives in the keychain).
  add email --imap-host HOST --username USER --paired-address ADDR
        [--imap-port N] [--imap-tls true|false] [--folder F]
        [--password-ref REF] [--smtp-host HOST] [--smtp-port N]
        [--smtp-tls true|false] [--smtp-username USER] [--smtp-password-ref REF]
        [--from-address ADDR] [--subject-marker TEXT] [--poll-interval-ms N]
        [--app-data PATH]
      Configure the user's own mailbox as a request surface.
  remove <telegram|email> [--app-data PATH]
      Disable the adapter, delete its config and clear its keychain credential.
  help
      Show this help.";

pub fn run(args: &[String]) -> Result<(), String> {
    let command = args.first().map(String::as_str).unwrap_or("help");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    match command {
        "status" => status(rest),
        "pair" => pair(rest),
        "add" => add(rest),
        "remove" => remove(rest),
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        other => Err(format!("unknown channel command: {other}\n\n{HELP}")),
    }
}

fn status(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let value = channels::status_json(&app_data)?;
    if options.flag("json") {
        println!("{value}");
        return Ok(());
    }
    println!("{value}");
    Ok(())
}

fn pair(args: &[String]) -> Result<(), String> {
    let (positional, app_data) = split_positional_and_app_data(args)?;
    let telegram_pair = positional.first().is_some_and(|kind| kind == "telegram");
    let expected = if telegram_pair { 2..=3 } else { 2..=2 };
    if !expected.contains(&positional.len()) {
        return Err("pair needs <telegram|email> <identity>".to_string());
    }
    let mut config = load_config(&app_data)?;
    match positional[0].as_str() {
        "telegram" => {
            if positional[1]
                .chars()
                .all(|character| character.is_ascii_digit())
            {
                let mut telegram = config.telegram.clone().unwrap_or_else(default_telegram);
                telegram.paired_user_id = positional[1].clone();
                if let Some(chat_id) = positional.get(2) {
                    if chat_id.is_empty() || !chat_id.chars().all(|c| c.is_ascii_digit()) {
                        return Err("Telegram chat ID must be numeric".to_string());
                    }
                    telegram.chat_id = Some(chat_id.clone());
                    telegram.approval_alerts = true;
                }
                telegram.enabled = true;
                config.telegram = Some(telegram);
            } else {
                return Err("Telegram pairing needs a numeric user ID".to_string());
            }
        }
        "email" => {
            let email = config
                .email
                .as_mut()
                .ok_or_else(|| "configure email with `channel add email` first".to_string())?;
            email.paired_address = positional[1].clone();
            email.enabled = true;
        }
        other => return Err(format!("unknown channel {other}")),
    }
    save_config(&app_data, &config)?;
    println!(
        "{{\"paired\":{{\"channel\":\"{}\",\"identity\":\"{}\"}}}}",
        positional[0], positional[1]
    );
    Ok(())
}

fn add(args: &[String]) -> Result<(), String> {
    let Some(kind) = args.first() else {
        return Err("add needs <telegram|email>".to_string());
    };
    let options = Options::parse(&args[1..])?;
    let app_data = options.app_data()?;
    let mut config = load_config(&app_data)?;
    match kind.as_str() {
        "telegram" => config.telegram = Some(telegram_from_options(&options)?),
        "email" => config.email = Some(email_from_options(&options)?),
        other => return Err(format!("unknown channel {other}")),
    }
    save_config(&app_data, &config)?;
    println!("{{\"added\":\"{kind}\",\"enabled\":true}}");
    Ok(())
}

fn telegram_from_options(options: &Options) -> Result<TelegramSettings, String> {
    let paired_user_id = options
        .value("paired-user-id")
        .ok_or("--paired-user-id is required")?
        .to_string();
    if !paired_user_id
        .chars()
        .all(|character| character.is_ascii_digit())
    {
        return Err("--paired-user-id must be a numeric Telegram user ID".to_string());
    }
    let chat_id = optional_numeric_option(options, "chat-id")?
        .ok_or("--chat-id is required for a Telegram channel")?;
    let defaults = default_telegram();
    Ok(TelegramSettings {
        enabled: true,
        api_base_url: options
            .value("api-base-url")
            .unwrap_or(&defaults.api_base_url)
            .to_string(),
        credential_ref: options
            .value("credential-ref")
            .unwrap_or(&defaults.credential_ref)
            .to_string(),
        paired_user_id,
        chat_id: Some(chat_id),
        approval_alerts: bool_value(options, "approval-alerts", true)?,
        poll_timeout_secs: options.u64("poll-timeout-secs", 1)?,
    })
}

fn email_from_options(options: &Options) -> Result<EmailSettings, String> {
    let imap_host = options
        .value("imap-host")
        .ok_or("--imap-host is required")?;
    let username = options.value("username").ok_or("--username is required")?;
    let paired_address = options
        .value("paired-address")
        .ok_or("--paired-address is required")?;
    Ok(EmailSettings {
        enabled: true,
        imap_host: imap_host.to_string(),
        imap_port: port(options, "imap-port", 993)?,
        imap_tls: bool_value(options, "imap-tls", true)?,
        folder: options.value("folder").unwrap_or("INBOX").to_string(),
        username: username.to_string(),
        password_ref: options
            .value("password-ref")
            .unwrap_or("keychain:hutch/email/password")
            .to_string(),
        smtp_host: options.value("smtp-host").map(str::to_string),
        smtp_port: port(options, "smtp-port", 465)?,
        smtp_tls: bool_value(options, "smtp-tls", true)?,
        smtp_username: options.value("smtp-username").map(str::to_string),
        smtp_password_ref: options.value("smtp-password-ref").map(str::to_string),
        from_address: options.value("from-address").map(str::to_string),
        paired_address: paired_address.to_string(),
        subject_marker: options.value("subject-marker").map(str::to_string),
        poll_interval_ms: options.u64("poll-interval-ms", 1000)?,
    })
}

fn remove(args: &[String]) -> Result<(), String> {
    let (positional, app_data) = split_positional_and_app_data(args)?;
    let Some(kind) = positional.first() else {
        return Err("remove needs <telegram|email>".to_string());
    };
    let mut config = load_config(&app_data)?;
    let refs: Vec<String> = match kind.as_str() {
        "telegram" => config
            .telegram
            .take()
            .map(|item| vec![item.credential_ref])
            .ok_or_else(|| "telegram channel is not configured".to_string())?,
        "email" => config
            .email
            .take()
            .map(|item| {
                let mut refs = vec![item.password_ref];
                if let Some(extra) = item.smtp_password_ref {
                    refs.push(extra);
                }
                refs
            })
            .ok_or_else(|| "email channel is not configured".to_string())?,
        other => return Err(format!("unknown channel {other}")),
    };
    save_config(&app_data, &config)?;
    for reference in refs {
        clear_credential(&reference)?;
    }
    println!("{{\"removed\":\"{kind}\",\"enabled\":false}}");
    Ok(())
}

fn default_telegram() -> TelegramSettings {
    TelegramSettings {
        enabled: false,
        api_base_url: "https://api.telegram.org".to_string(),
        credential_ref: "keychain:hutch/telegram/bot-token".to_string(),
        paired_user_id: String::new(),
        chat_id: None,
        approval_alerts: false,
        poll_timeout_secs: 1,
    }
}

fn split_positional_and_app_data(
    args: &[String],
) -> Result<(Vec<String>, std::path::PathBuf), String> {
    let mut positional = Vec::new();
    let mut app_data = None;
    let mut index = 0;
    while index < args.len() {
        let argument = &args[index];
        if argument == "--app-data" {
            let value = args.get(index + 1).ok_or("--app-data needs a value")?;
            app_data = Some(std::path::PathBuf::from(value));
            index += 2;
            continue;
        }
        if argument.starts_with("--") {
            return Err(format!("unexpected option {argument}"));
        }
        positional.push(argument.clone());
        index += 1;
    }
    let app_data = match app_data {
        Some(path) => path,
        None => {
            hutch_daemon::supervisor::paths::app_data_dir().map_err(|error| error.to_string())?
        }
    };
    Ok((positional, app_data))
}

fn port(options: &Options, key: &str, default: u16) -> Result<u16, String> {
    let value = options.u64(key, u64::from(default))?;
    u16::try_from(value).map_err(|_| format!("--{key} is out of range"))
}

fn optional_numeric_option(options: &Options, key: &str) -> Result<Option<String>, String> {
    let Some(value) = options.value(key) else {
        return Ok(None);
    };
    if value.is_empty() || !value.chars().all(|character| character.is_ascii_digit()) {
        return Err(format!("--{key} must be a numeric ID"));
    }
    Ok(Some(value.to_string()))
}

fn bool_value(options: &Options, key: &str, default: bool) -> Result<bool, String> {
    match options.value(key) {
        None => Ok(default),
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        Some(_) => Err(format!("--{key} must be true or false")),
    }
}
