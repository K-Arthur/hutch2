use super::*;

fn ip(text: &str) -> IpAddr {
    text.parse().expect("ip")
}

#[test]
fn classifies_addresses_that_must_not_be_reached() {
    assert_eq!(classify(ip("127.0.0.1")), AddressClass::Loopback);
    assert_eq!(classify(ip("::1")), AddressClass::Loopback);
    assert_eq!(classify(ip("169.254.169.254")), AddressClass::Metadata);
    assert_eq!(classify(ip("fd00:ec2::254")), AddressClass::Metadata);
    assert_eq!(classify(ip("100.100.100.200")), AddressClass::Metadata);
    assert_eq!(classify(ip("169.254.1.1")), AddressClass::LinkLocal);
    assert_eq!(classify(ip("fe80::1")), AddressClass::LinkLocal);
    for private in [
        "10.0.0.1",
        "172.16.4.4",
        "192.168.1.1",
        "100.64.0.1",
        "fd12::1",
    ] {
        assert_eq!(classify(ip(private)), AddressClass::Private, "{private}");
    }
    for reserved in [
        "0.0.0.0",
        "224.0.0.1",
        "255.255.255.255",
        "192.0.2.1",
        "::",
        "ff02::1",
    ] {
        assert_eq!(classify(ip(reserved)), AddressClass::Reserved, "{reserved}");
    }
    assert_eq!(classify(ip("93.184.216.34")), AddressClass::Public);
    assert_eq!(classify(ip("2606:4700::1111")), AddressClass::Public);
}

#[test]
fn ipv6_wrappers_are_classified_by_the_ipv4_inside() {
    assert_eq!(
        classify(ip("::ffff:169.254.169.254")),
        AddressClass::Metadata
    );
    assert_eq!(classify(ip("64:ff9b::a9fe:a9fe")), AddressClass::Metadata);
    assert_eq!(classify(ip("2002:0a00:0001::")), AddressClass::Private);
    assert_eq!(classify(ip("::ffff:127.0.0.1")), AddressClass::Loopback);
}

#[test]
fn parses_targets_and_refuses_credentials_in_the_url() {
    let target = parse_target("HTTPS://Example.com:8443/mcp?x=1").expect("target");
    assert_eq!(target.origin.scheme, "https");
    assert_eq!(target.origin.host, "example.com");
    assert_eq!(target.origin.port, 8443);
    assert_eq!(target.path, "/mcp?x=1");
    let v6 = parse_target("http://[::1]:9000").expect("v6");
    assert_eq!(v6.origin.authority(), "[::1]:9000");
    assert_eq!(v6.path, "/");
    for bad in [
        "https://user:pw@example.com/",
        "https://example.com/a#frag",
        "ftp://example.com/",
        "https://exa mple.com/",
        "https://:443/",
        "https://example.com:0/",
        "https://example.com:99999/",
        "https://[zz]/",
    ] {
        assert!(parse_target(bad).is_err(), "{bad}");
    }
}

#[test]
fn admit_requires_https_off_loopback_and_refuses_unsafe_literals() {
    let local = admit(&parse_target("http://127.0.0.1:9/").unwrap(), false).expect("loopback");
    assert_eq!(local.address, "127.0.0.1:9".parse().unwrap());
    assert_eq!(local.curl_resolve(), "127.0.0.1:9:127.0.0.1");
    let plain = parse_target("http://93.184.216.34/mcp").unwrap();
    assert!(admit(&plain, false).unwrap_err().contains("must use https"));
    let metadata = parse_target("https://169.254.169.254/latest").unwrap();
    assert!(admit(&metadata, true).unwrap_err().contains("metadata"));
    let lan = parse_target("https://192.168.1.10/mcp").unwrap();
    assert!(
        admit(&lan, false)
            .unwrap_err()
            .contains("allow_private_network")
    );
    assert!(admit(&lan, true).is_ok());
    let v6 = admit(&parse_target("https://[2606:4700::1111]/").unwrap(), false).unwrap();
    assert_eq!(v6.curl_resolve(), "2606:4700::1111:443:[2606:4700::1111]");
}

#[test]
fn localhost_names_must_resolve_to_loopback() {
    assert_eq!(
        check_class("x", AddressClass::Public, true, true).unwrap_err(),
        "x resolves to a localhost name that resolves off this computer"
    );
    assert!(check_class("x", AddressClass::Loopback, true, false).is_ok());
}

#[test]
fn sse_endpoint_must_stay_on_the_configured_origin() {
    let base = parse_target("https://mcp.example.com/v1/sse?k=1").unwrap();
    let same = |e: &str| same_origin_endpoint(&base, e).map(|t| t.path);
    assert_eq!(same("/messages?s=2").unwrap(), "/messages?s=2");
    assert_eq!(same("messages").unwrap(), "/v1/messages");
    assert_eq!(same("https://mcp.example.com/m").unwrap(), "/m");
    for other in [
        "https://evil.example.net/m",
        "http://mcp.example.com/m",
        "https://mcp.example.com:444/m",
        "//evil.example.net/m",
    ] {
        let error = same_origin_endpoint(&base, other).unwrap_err();
        assert!(
            error.contains("refused") || error.contains("malformed"),
            "{other}"
        );
    }
}
