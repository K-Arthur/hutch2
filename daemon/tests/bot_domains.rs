//! Per-assistant browser sites: host validation, grant bounds and the bot
//! config schema bump.

use hutch_daemon::bots::config::{
    AllowedDomain, MAX_ALLOWED_DOMAINS, config_to_json, normalize_domain, parse_allowed_domains,
    parse_config,
};
use hutch_daemon::json::{self, Json};

fn base_config(extra: &str) -> Json {
    let text = format!(
        r#"{{"schema_version":"1.3.0","id":"research","name":"Research","face":"robot",
          "job_description":"reads","persona":"be brief","tools":["hutch.computer_open"],
          "workspace":"/tmp/ws","schedule":{{"kind":"manual"}},"triggers":[],"memory":{{"shared_with":[]}},
          "delegates":[]{extra}}}"#
    );
    json::parse(&text).expect("json")
}

#[test]
fn a_site_is_normalized_to_a_bare_host_and_bad_input_is_refused() {
    assert_eq!(
        normalize_domain("  Shop.Example.COM  ").as_deref().ok(),
        Some("shop.example.com")
    );
    assert_eq!(
        normalize_domain("127.0.0.1").as_deref().ok(),
        Some("127.0.0.1")
    );
    assert_eq!(
        normalize_domain("localhost").as_deref().ok(),
        Some("localhost")
    );
    for bad in [
        "",
        "https://shop.example.com",
        "shop.example.com/cart",
        "shop.example.com:443",
        "user@shop.example.com",
        "*.example.com",
        ".example.com",
        "example.com.",
        "a..example.com",
        "-bad.example.com",
        "bad-.example.com",
        "shop example.com",
        "shop.example.com\n",
        "ex\u{00e4}mple.com",
        &"a".repeat(64),
        &format!("{}.com", "a.".repeat(126)),
    ] {
        assert!(normalize_domain(bad).is_err(), "{bad:?} was accepted");
    }
}

#[test]
fn a_grant_matches_exact_hosts_or_their_subdomains_only() {
    let exact = AllowedDomain {
        value: "shop.example.com".to_string(),
        include_subdomains: false,
        added_at: String::new(),
    };
    assert!(exact.covers("shop.example.com"));
    assert!(exact.covers("SHOP.example.com"));
    assert!(!exact.covers("checkout.shop.example.com"));
    let sub = AllowedDomain {
        include_subdomains: true,
        ..exact
    };
    assert!(sub.covers("shop.example.com"));
    assert!(sub.covers("checkout.shop.example.com"));
    assert!(!sub.covers("shop.example.com.evil.test"));
    assert!(!sub.covers("notshop.example.com"));
}

#[test]
fn the_old_bot_schema_refuses_the_new_field_and_the_new_schema_round_trips() {
    let legacy = json::parse(
        r#"{"schema_version":"1.2.0","id":"research","name":"Research","face":"robot",
            "job_description":"reads","persona":"be brief","tools":[],
            "workspace":"/tmp/ws","schedule":{"kind":"manual"},"triggers":[],
            "memory":{"shared_with":[]},"delegates":[],
            "allowed_domains":[{"value":"shop.example.com","include_subdomains":true,"added_at":"2026-12-20T00:00:00Z"}]}"#,
    )
    .expect("json");
    assert!(parse_config(&legacy).is_err());
    let config = parse_config(&base_config(
        r#","allowed_domains":[{"value":"shop.example.com","include_subdomains":true,"added_at":"2026-12-20T00:00:00Z"}]"#,
    ))
    .expect("config");
    assert_eq!(config.allowed_domains.len(), 1);
    let written = config_to_json(&config);
    assert_eq!(
        written.get("schema_version").and_then(Json::as_str),
        Some("1.3.0")
    );
    assert_eq!(
        parse_config(&written).expect("reparse").allowed_domains,
        config.allowed_domains
    );
}

#[test]
fn duplicate_and_oversized_site_lists_are_refused() {
    let duplicate = r#","allowed_domains":[
        {"value":"shop.example.com","include_subdomains":true,"added_at":""},
        {"value":"SHOP.example.com","include_subdomains":false,"added_at":""}]"#;
    assert!(parse_config(&base_config(duplicate)).is_err());
    let entries = (0..=MAX_ALLOWED_DOMAINS)
        .map(|index| {
            format!(
                r#"{{"value":"site{index}.example.com","include_subdomains":false,"added_at":""}}"#
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let oversized = format!(r#","allowed_domains":[{entries}]"#);
    assert!(parse_config(&base_config(&oversized)).is_err());
    let parsed = parse_allowed_domains(Some(
        &json::parse(r#"[{"value":"x.example.com","extra":1}]"#).expect("json"),
    ));
    assert!(parsed.is_err());
}
