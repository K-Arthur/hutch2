//! Endpoint URL validation and loopback/private-network guards.
//!
//! Custom local endpoints must not expose the daemon or reach cloud metadata
//! and private networks accidentally. The guard validates URL shape, rejects
//! credentials/fragments, resolves names and checks every resolved address,
//! and never follows redirects. Local built-in profiles stay on loopback HTTP;
//! custom endpoints allow loopback HTTP or public HTTPS.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};

const MAX_URL_BYTES: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndpointPolicy {
    /// Only loopback http: used by built-in local servers.
    LoopbackOnly,
    /// Loopback http or public https: used by custom OpenAI-compatible endpoints.
    Custom,
    /// Public https only: used for remote provider records.
    PublicHttps,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedEndpoint {
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub path: String,
}

/// Validate an endpoint URL for the requested policy without resolving DNS.
pub fn validate_url(value: &str, policy: EndpointPolicy) -> Result<ParsedEndpoint, String> {
    let endpoint = parse_endpoint(value, false)?;
    validate_endpoint(endpoint, policy)
}

fn validate_endpoint(
    endpoint: ParsedEndpoint,
    policy: EndpointPolicy,
) -> Result<ParsedEndpoint, String> {
    let host_literal = endpoint.host.parse::<IpAddr>().ok();
    let loopback_name = endpoint.host.eq_ignore_ascii_case("localhost");
    match policy {
        EndpointPolicy::LoopbackOnly => {
            if endpoint.scheme != "http" {
                return Err("a local endpoint must use http:// on loopback".to_string());
            }
            if !is_loopback_host(&endpoint.host, host_literal) && !loopback_name {
                return Err("a local endpoint must name 127.0.0.1, localhost or ::1".to_string());
            }
        }
        EndpointPolicy::Custom => {
            if !matches!(endpoint.scheme.as_str(), "http" | "https") {
                return Err("a custom endpoint must use http:// or https://".to_string());
            }
            if endpoint.scheme == "http"
                && !is_loopback_host(&endpoint.host, host_literal)
                && !loopback_name
            {
                return Err(
                    "plain http:// is only allowed on loopback; remote custom endpoints need https://"
                        .to_string(),
                );
            }
            if endpoint.scheme == "https"
                && (is_loopback_host(&endpoint.host, host_literal) || loopback_name)
            {
                return Err("loopback custom endpoints must use http://".to_string());
            }
        }
        EndpointPolicy::PublicHttps => {
            if endpoint.scheme != "https" {
                return Err("a remote provider endpoint must use https://".to_string());
            }
        }
    }
    if let Some(ip) = host_literal {
        validate_ip(ip, policy, &endpoint.host)?;
    }
    Ok(endpoint)
}

/// Validate URL shape and every resolved address for the requested policy.
/// Returning resolved addresses lets the HTTP transport pin the connection
/// and avoid a second DNS lookup (DNS rebinding).
pub fn resolve_endpoint(
    value: &str,
    policy: EndpointPolicy,
) -> Result<(ParsedEndpoint, Vec<SocketAddr>), String> {
    let endpoint = validate_url(value, policy)?;
    resolve_parsed(endpoint, policy)
}

/// Validate and resolve a request URL whose path or query may carry provider
/// parameters (for example `/view?filename=...`). Base endpoints still use
/// `resolve_endpoint`, which rejects query strings and fragments.
pub fn resolve_request_endpoint(
    value: &str,
    policy: EndpointPolicy,
) -> Result<(ParsedEndpoint, Vec<SocketAddr>), String> {
    let endpoint = validate_endpoint(parse_endpoint(value, true)?, policy)?;
    resolve_parsed(endpoint, policy)
}

fn resolve_parsed(
    endpoint: ParsedEndpoint,
    policy: EndpointPolicy,
) -> Result<(ParsedEndpoint, Vec<SocketAddr>), String> {
    let addresses = resolve_host(&endpoint.host, endpoint.port)?;
    for address in &addresses {
        validate_ip(address.ip(), policy, &endpoint.host)?;
    }
    Ok((endpoint, addresses))
}

/// Resolve a host to its socket addresses without applying policy.
pub fn resolve_host(host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let addresses = (host, port)
        .to_socket_addrs()
        .map_err(|error| format!("cannot resolve {host}: {error}"))?
        .collect::<Vec<_>>();
    if addresses.is_empty() {
        return Err(format!("no address for {host}"));
    }
    Ok(addresses)
}

/// Validate one resolved IP address against the policy.
pub fn validate_ip(ip: IpAddr, policy: EndpointPolicy, host: &str) -> Result<(), String> {
    match policy {
        EndpointPolicy::LoopbackOnly => {
            if !ip.is_loopback() {
                return Err(format!("{host} resolves to non-loopback address {ip}"));
            }
            Ok(())
        }
        EndpointPolicy::Custom => {
            if ip.is_loopback() {
                return Ok(());
            }
            if is_blocked_ip(ip) {
                return Err(format!(
                    "{host} resolves to private, link-local or reserved address {ip}; refusing SSRF-prone endpoint"
                ));
            }
            Ok(())
        }
        EndpointPolicy::PublicHttps => {
            if is_blocked_ip(ip) {
                return Err(format!(
                    "{host} resolves to private, link-local or reserved address {ip}; refusing SSRF-prone endpoint"
                ));
            }
            Ok(())
        }
    }
}

fn parse_endpoint(value: &str, allow_query: bool) -> Result<ParsedEndpoint, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_URL_BYTES {
        return Err("endpoint URL is empty or longer than 2048 bytes".to_string());
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err("endpoint URL contains whitespace or control characters".to_string());
    }
    if trimmed.contains('#') || (!allow_query && trimmed.contains('?')) {
        return Err("endpoint URL must not contain a query string or fragment".to_string());
    }
    let (scheme, rest) = trimmed
        .split_once("://")
        .ok_or_else(|| "endpoint URL has no scheme".to_string())?;
    let scheme = scheme.to_ascii_lowercase();
    let (authority, raw_path) = match rest.find(['/', '?']) {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, ""),
    };
    let path = if raw_path.is_empty() {
        "/".to_string()
    } else if raw_path.starts_with('?') {
        format!("/{raw_path}")
    } else {
        raw_path.to_string()
    };
    if authority.contains('@') {
        return Err("endpoint URL must not contain user info credentials".to_string());
    }
    let (host, port) = split_authority(authority, &scheme)?;
    if host.is_empty() {
        return Err("endpoint URL has no host".to_string());
    }
    Ok(ParsedEndpoint {
        scheme,
        host,
        port,
        path,
    })
}

fn split_authority(authority: &str, scheme: &str) -> Result<(String, u16), String> {
    let default = if scheme == "https" { 443 } else { 80 };
    if let Some(rest) = authority.strip_prefix('[')
        && let Some((host, tail)) = rest.split_once(']')
    {
        let port = match tail.strip_prefix(':') {
            Some(port) => port
                .parse()
                .map_err(|_| format!("invalid port in {authority}"))?,
            None => default,
        };
        return Ok((host.to_string(), port));
    }
    match authority.rsplit_once(':') {
        Some((host, port))
            if !host.is_empty() && port.chars().all(|value| value.is_ascii_digit()) =>
        {
            Ok((
                host.to_string(),
                port.parse()
                    .map_err(|_| format!("invalid port in {authority}"))?,
            ))
        }
        _ => Ok((authority.to_string(), default)),
    }
}

fn is_loopback_host(host: &str, literal: Option<IpAddr>) -> bool {
    match literal {
        Some(ip) => ip.is_loopback(),
        None => host.eq_ignore_ascii_case("localhost"),
    }
}

/// Private, link-local (including cloud metadata 169.254.169.254),
/// carrier-grade NAT, unspecified, multicast and documentation/reserved space.
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_blocked_v4(ip),
        IpAddr::V6(ip) => is_blocked_v6(ip),
    }
}

fn is_blocked_v4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || octets[0] == 0
        || octets[0] >= 240
        || (octets[0] == 192 && octets[1] == 88 && octets[2] == 99)
        || octets[0] == 100 && (64..128).contains(&octets[1])
        || octets[0] == 198 && matches!(octets[1], 18 | 19)
}

fn is_blocked_v6(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_blocked_v4(mapped);
    }
    let segments = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || segments[0] & 0xfe00 == 0xfc00
        || segments[0] & 0xffc0 == 0xfe80
        || segments[0] & 0xffc0 == 0xfec0
        || (segments[0] == 0x2001 && segments[1] == 0x0db8)
        || (segments[0] == 0x0064 && segments[1] == 0xff9b)
        || segments[0] == 0x2002
        || (segments[0] == 0x2001 && segments[1] == 0)
        || segments[..6] == [0, 0, 0, 0, 0, 0]
}

#[cfg(test)]
#[path = "network_tests.rs"]
mod tests;
