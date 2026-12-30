//! Domain allowlist, private-address and DNS checks for the browser egress
//! proxy, using the same policy file and matching rules as the tool gate.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::time::Duration;

use hutch_policy::{ActionClass, DomainEntry};

use crate::policy::config::PolicyFiles;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
pub(super) const IO_TIMEOUT: Duration = Duration::from_secs(300);

fn allowed_entry(app_data: &Path, bot_id: &str, host: &str) -> Result<DomainEntry, String> {
    let files = PolicyFiles::load(app_data);
    if !files.config.available {
        return Err("the policy is unavailable".to_string());
    }
    let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
    let bot = crate::bots::config::load_optional(app_data, bot_id)
        .map_err(|error| format!("the assistant config cannot be read: {error}"))?
        .ok_or_else(|| "the assistant has no allowed sites".to_string())?;
    if !bot.allowed_domains.iter().any(|site| site.covers(&host)) {
        return Err(format!("{host} is not in the assistant's allowed sites"));
    }
    let entry = files
        .config
        .allowlists
        .domains
        .iter()
        .find(|entry| entry.covers(ActionClass::Network) && entry_covers(entry, &host))
        .cloned()
        .ok_or_else(|| format!("{host} is not in the allowed domains"))?;
    if private_name(&host) && !entry.private {
        return Err(format!(
            "{host} is a private host without a private allowlist entry"
        ));
    }
    Ok(entry)
}

pub(super) fn entry_covers(entry: &DomainEntry, host: &str) -> bool {
    let value = entry.value.to_ascii_lowercase();
    if entry.include_subdomains {
        host == value || host.ends_with(&format!(".{value}"))
    } else {
        host == value
    }
}

fn private_name(host: &str) -> bool {
    let host = host.trim_matches(['[', ']']);
    if host == "localhost" || host.ends_with(".local") {
        return true;
    }
    host.parse::<IpAddr>().is_ok_and(ip_is_private)
}

pub(super) fn ip_is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => private_v4(ip),
        IpAddr::V6(ip) => private_v6(ip),
    }
}

fn private_v4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || octets[0] == 0
        || octets[0] >= 240
        || (octets[0] == 100 && (64..=127).contains(&octets[1]))
}

fn private_v6(ip: Ipv6Addr) -> bool {
    ip.to_ipv4_mapped().is_some_and(private_v4)
        || ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (ip.segments()[0] & 0xfe00) == 0xfc00
        || (ip.segments()[0] & 0xffc0) == 0xfe80
}

pub(super) fn connect_allowed(
    app_data: &Path,
    bot_id: &str,
    host: &str,
    port: u16,
    granted: &HashSet<String>,
) -> Result<TcpStream, String> {
    let entry = allowed_entry(app_data, bot_id, host)?;
    if !entry.auto_allow && !granted.contains(&host.to_ascii_lowercase()) {
        return Err(format!(
            "{host} is allowlisted but not approved for this browser session"
        ));
    }
    let addresses: Vec<SocketAddr> = match host.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => (host, port)
            .to_socket_addrs()
            .map_err(|error| format!("cannot resolve {host}: {error}"))?
            .collect(),
    };
    if addresses.is_empty() {
        return Err(format!("{host} resolved to no address"));
    }
    if !entry.private && addresses.iter().any(|addr| ip_is_private(addr.ip())) {
        return Err(format!(
            "{host} resolves to a private address and its allowlist entry is not private"
        ));
    }
    for address in addresses {
        if let Ok(stream) = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
            let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
            let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
            return Ok(stream);
        }
    }
    Err(format!("cannot connect to {host}:{port}"))
}
