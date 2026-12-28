//! Network admission for HTTP MCP servers. A URL is parsed once, every address
//! its host resolves to is classified, and the first admitted address is pinned
//! for the life of the client so a later DNS answer cannot move the connection
//! (DNS rebinding). Plain `http://` is admitted only for loopback hosts, cloud
//! metadata and link-local addresses are never admitted, private networks only
//! when the server config says `allow_private_network`, and an SSE `endpoint`
//! event must stay on the origin the user configured.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub scheme: String,
    pub host: String,
    pub port: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub origin: Origin,
    /// Path plus query, always starting with `/`.
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressClass {
    Loopback,
    Private,
    LinkLocal,
    Metadata,
    Reserved,
    Public,
}

/// A target whose host resolved to an address the policy accepts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Admitted {
    pub target: Target,
    pub address: SocketAddr,
}

impl Origin {
    /// `host:port` as it goes in a `Host` header and a curl `resolve` entry.
    pub fn authority(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    /// `scheme://host:port`, safe to show: it never carries a path or query.
    pub fn display(&self) -> String {
        format!("{}://{}", self.scheme, self.authority())
    }
}

impl Admitted {
    /// The curl `resolve` value that pins this connection to `address`.
    pub fn curl_resolve(&self) -> String {
        let ip = match self.address.ip() {
            IpAddr::V6(ip) => format!("[{ip}]"),
            IpAddr::V4(ip) => ip.to_string(),
        };
        format!(
            "{}:{}:{ip}",
            self.target.origin.host, self.target.origin.port
        )
    }

    pub fn url(&self) -> String {
        format!("{}{}", self.target.origin.display(), self.target.path)
    }
}

pub fn parse_target(url: &str) -> Result<Target, String> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| "MCP url must start with http:// or https://".to_string())?;
    let scheme = scheme.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "http" => 80,
        "https" => 443,
        _ => return Err("MCP url must start with http:// or https://".to_string()),
    };
    if rest.contains('#') || rest.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("MCP url is malformed".to_string());
    }
    let split = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(split);
    if authority.contains('@') {
        return Err("MCP url must not carry a user name or password".to_string());
    }
    let (host, port) = split_authority(authority, default_port)?;
    let path = match path {
        "" => "/".to_string(),
        p if p.starts_with('?') => format!("/{p}"),
        p => p.to_string(),
    };
    let origin = Origin { scheme, host, port };
    Ok(Target { origin, path })
}

fn split_authority(authority: &str, default_port: u16) -> Result<(String, u16), String> {
    let malformed = || "MCP url host is malformed".to_string();
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (host, after) = rest.split_once(']').ok_or_else(malformed)?;
        host.parse::<Ipv6Addr>().map_err(|_| malformed())?;
        (host, after.strip_prefix(':'))
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    let port = match port {
        None => default_port,
        Some(text) => text.parse::<u16>().map_err(|_| malformed())?,
    };
    let valid = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':');
    if host.is_empty() || port == 0 || !host.chars().all(valid) {
        return Err(malformed());
    }
    Ok((host.to_ascii_lowercase(), port))
}

pub fn classify(ip: IpAddr) -> AddressClass {
    match ip {
        IpAddr::V4(ip) => classify_v4(ip),
        IpAddr::V6(ip) => classify_v6(ip),
    }
}

fn classify_v4(ip: Ipv4Addr) -> AddressClass {
    let [a, b, c, _] = ip.octets();
    if ip.is_loopback() {
        return AddressClass::Loopback;
    }
    if ip == Ipv4Addr::new(169, 254, 169, 254) || ip == Ipv4Addr::new(100, 100, 100, 200) {
        return AddressClass::Metadata;
    }
    if ip.is_link_local() {
        return AddressClass::LinkLocal;
    }
    if ip.is_private() || (a == 100 && (64..128).contains(&b)) {
        return AddressClass::Private;
    }
    let reserved = a == 0
        || a >= 224
        || (a == 192 && b == 0 && (c == 0 || c == 2))
        || (a == 198 && (b == 18 || b == 19))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113);
    if reserved {
        AddressClass::Reserved
    } else {
        AddressClass::Public
    }
}

fn classify_v6(ip: Ipv6Addr) -> AddressClass {
    if let Some(v4) = embedded_v4(ip) {
        return classify_v4(v4);
    }
    let segments = ip.segments();
    if ip.is_loopback() {
        return AddressClass::Loopback;
    }
    if segments[..4] == [0xfd00, 0x0ec2, 0, 0] {
        return AddressClass::Metadata;
    }
    if segments[0] & 0xffc0 == 0xfe80 {
        return AddressClass::LinkLocal;
    }
    if segments[0] & 0xfe00 == 0xfc00 {
        return AddressClass::Private;
    }
    let reserved = ip.is_unspecified()
        || segments[0] & 0xff00 == 0xff00
        || (segments[0] == 0x2001 && segments[1] == 0x0db8)
        || segments[0] & 0xe000 != 0x2000;
    if reserved {
        AddressClass::Reserved
    } else {
        AddressClass::Public
    }
}

/// The IPv4 address hidden in a mapped (`::ffff:a.b.c.d`), NAT64
/// (`64:ff9b::/96`) or 6to4 (`2002::/16`) IPv6 address.
fn embedded_v4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return Some(v4);
    }
    let s = ip.segments();
    let from = |hi: u16, lo: u16| Ipv4Addr::from((u32::from(hi) << 16) | u32::from(lo));
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return Some(from(s[6], s[7]));
    }
    if s[0] == 0x2002 {
        return Some(from(s[1], s[2]));
    }
    None
}

fn is_loopback_name(host: &str) -> bool {
    host == "localhost" || host.ends_with(".localhost")
}

/// Resolve and admit a target. Every address the host resolves to must be
/// acceptable, not just the first, so a mixed answer cannot slip a private
/// address past the check.
pub fn admit(target: &Target, allow_private: bool) -> Result<Admitted, String> {
    let shown = target.origin.display();
    let addresses: Vec<SocketAddr> = match target.origin.host.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, target.origin.port)],
        Err(_) => (target.origin.host.as_str(), target.origin.port)
            .to_socket_addrs()
            .map_err(|_| format!("{shown} did not resolve"))?
            .collect(),
    };
    let first = *addresses
        .first()
        .ok_or_else(|| format!("{shown} did not resolve"))?;
    let loopback_name = is_loopback_name(&target.origin.host);
    for address in &addresses {
        let class = classify(address.ip());
        check_class(&shown, class, loopback_name, allow_private)?;
    }
    let loopback = classify(first.ip()) == AddressClass::Loopback;
    if target.origin.scheme != "https" && !loopback {
        return Err(format!("{shown} must use https"));
    }
    Ok(Admitted {
        target: target.clone(),
        address: first,
    })
}

fn check_class(
    shown: &str,
    class: AddressClass,
    loopback_name: bool,
    allow_private: bool,
) -> Result<(), String> {
    let refused = match class {
        AddressClass::Loopback => return Ok(()),
        _ if loopback_name => "a localhost name that resolves off this computer",
        AddressClass::Public => return Ok(()),
        AddressClass::Private if allow_private => return Ok(()),
        AddressClass::Private => "a private network address (set allow_private_network)",
        AddressClass::Metadata => "a cloud metadata address",
        AddressClass::LinkLocal => "a link-local address",
        AddressClass::Reserved => "a reserved address",
    };
    Err(format!("{shown} resolves to {refused}"))
}

/// Resolve an SSE `endpoint` event against the stream URL. The result must be
/// on the same origin; anything else would send the server's credentials to a
/// host the user never configured.
pub fn same_origin_endpoint(base: &Target, endpoint: &str) -> Result<Target, String> {
    let resolved = if endpoint.contains("://") {
        parse_target(endpoint)?
    } else if endpoint.starts_with("//") {
        parse_target(&format!("{}:{endpoint}", base.origin.scheme))?
    } else {
        let path = if endpoint.starts_with('/') {
            endpoint.to_string()
        } else {
            let dir = base.path.split('?').next().unwrap_or("/");
            let dir = &dir[..=dir.rfind('/').unwrap_or(0)];
            format!("{dir}{endpoint}")
        };
        parse_target(&format!("{}{path}", base.origin.display()))?
    };
    if resolved.origin != base.origin {
        return Err(format!(
            "SSE endpoint moved off {} to {}; refused",
            base.origin.display(),
            resolved.origin.display()
        ));
    }
    Ok(resolved)
}

#[cfg(test)]
#[path = "net_guard_tests.rs"]
mod tests;
