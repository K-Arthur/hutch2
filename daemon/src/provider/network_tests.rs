use super::*;

#[test]
fn loopback_policy_only_accepts_loopback_http() {
    assert!(validate_url("http://127.0.0.1:11434/v1", EndpointPolicy::LoopbackOnly).is_ok());
    assert!(validate_url("http://localhost:1234/v1", EndpointPolicy::LoopbackOnly).is_ok());
    assert!(validate_url("http://[::1]:8000/v1", EndpointPolicy::LoopbackOnly).is_ok());
    assert!(validate_url("https://127.0.0.1:11434/v1", EndpointPolicy::LoopbackOnly).is_err());
    assert!(validate_url("http://example.com/v1", EndpointPolicy::LoopbackOnly).is_err());
    assert!(
        validate_url(
            "http://127.0.0.1@example.com/v1",
            EndpointPolicy::LoopbackOnly
        )
        .is_err()
    );
    assert!(validate_url("http://localhost:1234/v1?x=1", EndpointPolicy::LoopbackOnly).is_err());
}

#[test]
fn custom_policy_allows_loopback_http_or_public_https_only() {
    assert!(validate_url("http://127.0.0.1:8080/v1", EndpointPolicy::Custom).is_ok());
    assert!(validate_url("https://api.example.com/v1", EndpointPolicy::Custom).is_ok());
    assert!(validate_url("http://api.example.com/v1", EndpointPolicy::Custom).is_err());
    assert!(validate_url("https://127.0.0.1:8443/v1", EndpointPolicy::Custom).is_err());
    assert!(validate_url("https://localhost:8443/v1", EndpointPolicy::Custom).is_err());
    assert!(validate_url("file:///etc/passwd", EndpointPolicy::Custom).is_err());
}

#[test]
fn private_link_local_metadata_and_mapped_addresses_are_blocked() {
    for ip in [
        "127.0.0.1",
        "10.0.0.1",
        "172.16.0.1",
        "192.168.1.5",
        "169.254.169.254",
        "100.64.0.1",
        "0.0.0.0",
        "224.0.0.1",
        "::1",
        "fc00::1",
        "fe80::1",
        "::ffff:127.0.0.1",
        "0.1.2.3",
        "240.0.0.1",
        "192.88.99.1",
        "64:ff9b::7f00:1",
        "2002:7f00:1::",
        "2001::1",
    ] {
        let parsed: IpAddr = ip.parse().expect("ip");
        assert!(is_blocked_ip(parsed), "{ip}");
    }
    for ip in ["1.1.1.1", "8.8.8.8", "2606:4700:4700::1111"] {
        let parsed: IpAddr = ip.parse().expect("ip");
        assert!(!is_blocked_ip(parsed), "{ip}");
    }
}

#[test]
fn local_resolution_rejects_dns_names_resolving_outside_loopback() {
    let error = resolve_endpoint("http://example.com:80/v1", EndpointPolicy::LoopbackOnly)
        .expect_err("non-loopback host");
    assert!(
        error.contains("resolve") || error.contains("localhost"),
        "{error}"
    );
}
