use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use hutch_daemon::channel::{self, Channel, ChannelConfig};
use hutch_daemon::instance::{self, Instance, Refusal, Role};
use hutch_daemon::supervisor::{Pin, Supervisor, SupervisorConfig, installed_record};

use super::failure::Failure;
use super::options::Options;

/// Take the folder, or say who holds it. A held folder carries a status of its
/// own, so that a client can tell "try again" from a failure.
fn claim(app_data: &Path) -> Result<Instance, Failure> {
    instance::acquire(app_data, Role::Serve).map_err(|refusal| Failure {
        message: refusal.message(app_data, Role::Serve),
        code: match refusal {
            Refusal::Occupied(_) => instance::OCCUPIED_EXIT,
            _ => 1,
        },
    })
}

pub fn run(args: &[String]) -> Result<(), Failure> {
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let pin = options.pin()?;
    let instance = claim(&app_data)?;
    let mut supervisor = Supervisor::new(supervisor_config(&options, &app_data, &pin))
        .map_err(|error| error.to_string())?;
    prepare_engine(&mut supervisor, &options, &app_data, &pin)?;
    let token = channel::resolve_token(options.value("token"), &app_data)
        .map_err(|error| format!("cannot resolve the channel token: {error}"))?;
    let port = options.u64("port", 8787)?;
    let port = u16::try_from(port).map_err(|_| "--port must be between 0 and 65535".to_string())?;
    let provider = options
        .value("provider")
        .unwrap_or("openrouter")
        .to_string();
    let model = options
        .value("model")
        .unwrap_or("deepseek/deepseek-v4.1-flash-1214")
        .to_string();
    let mut channel = Channel::start(
        supervisor,
        ChannelConfig {
            port,
            token,
            provider,
            model,
        },
    )
    .map_err(|error| format!("cannot start the channel: {error}"))?;
    channel
        .start_scheduler()
        .map_err(|error| format!("cannot start the scheduler: {error}"))?;
    // Without this record a refused second daemon would say "still starting" for
    // as long as this one runs, so a daemon that cannot write it does not run.
    instance
        .publish(
            channel.port(),
            channel::token_is_shared(options.value("token")),
        )
        .map_err(|error| format!("cannot record the port in the state folder: {error}"))?;
    println!("{{\"event\":\"listening\",\"port\":{}}}", channel.port());
    let _ = std::io::stdout().flush();
    channel.watch_clients();
    channel.wait();
    Ok(())
}

fn supervisor_config(options: &Options, app_data: &Path, pin: &Pin) -> SupervisorConfig {
    let mut config = SupervisorConfig::new(app_data.to_path_buf());
    config.pin = pin.clone();
    if let Some(directory) = options.value("config-dir") {
        config.config_dir = Some(PathBuf::from(directory));
    }
    if options.flag("no-health") {
        config.health_interval = Duration::from_secs(3_600);
    }
    // The agent starts this same binary as its MCP server for Hutch's tools.
    config.bridge_command = std::env::current_exe().ok();
    config
}

/// Install the engine when asked to, then start it if one is installed.
fn prepare_engine(
    supervisor: &mut Supervisor,
    options: &Options,
    app_data: &Path,
    pin: &Pin,
) -> Result<(), String> {
    if let Some(source) = options.value("source") {
        let installed = installed_record(app_data).map_err(|error| error.to_string())?;
        if options.flag("reinstall") || installed.is_none() {
            let (binary, unpacked) = hutch_daemon::supervisor::release::binary_from_source(
                Path::new(source),
                &app_data.join("bin"),
            )?;
            let result = supervisor
                .install(&binary, pin)
                .map_err(|error| error.to_string());
            if let Some(dir) = unpacked {
                let _ = std::fs::remove_dir_all(dir);
            }
            result?;
        }
    }
    if installed_record(app_data)
        .map_err(|error| error.to_string())?
        .is_some()
        && let Err(error) = supervisor.start()
    {
        eprintln!("hutch-daemon: engine start failed: {error}");
    }
    Ok(())
}

#[cfg(test)]
mod tests;
