//! The rendered ZeroClaw config must never let a tool call skip Hutch's gate.
//!
//! These tests read the TOML text the daemon writes, the same bytes ZeroClaw
//! loads, so a change to the renderer that widens what the model is offered or
//! what ZeroClaw approves on its own fails here.

use super::*;

/// ZeroClaw 0.9.0's `default_auto_approve()` at the pin
/// (zeroclaw-config/src/schema.rs:14105). A risk profile that leaves
/// `auto_approve` out gets this list through serde's default, which is how
/// `web_fetch`, `web_search_tool` and `browser_open` skipped
/// `session/request_permission` before.
const ZEROCLAW_DEFAULT_AUTO_APPROVE: &[&str] = &[
    "file_read",
    "memory_recall",
    "web_search_tool",
    "web_fetch",
    "calculator",
    "glob_search",
    "content_search",
    "image_info",
    "weather",
    "tool_search",
    "browser_open",
];

/// Built-ins that must never be offered in a Hutch session: ZeroClaw's own
/// scheduler, its browser and screenshot tools, and its other host tools that
/// act outside Hutch's routes. Hutch's routines and computer use go through
/// Hutch's own tools instead.
const NEVER_OFFERED: &[&str] = &[
    "*",
    "browser",
    "browser_open",
    "browser_delegate",
    "screenshot",
    "text_browser",
    "cron_add",
    "cron_list",
    "cron_remove",
    "cron_update",
    "cron_run",
    "cron_runs",
    "schedule",
    "web_search_tool",
    "spawn_subagent",
    "pushover",
    "email_read",
    "email_search",
    "image_gen",
];

fn entry(id: &str, delegates: &[&str]) -> AgentEntry {
    AgentEntry {
        id: id.to_string(),
        model: "m".to_string(),
        context_window: None,
        delegates: delegates.iter().map(|item| item.to_string()).collect(),
    }
}

/// The quoted names of the first `key = [...]` line inside `[section]`.
fn list_in(text: &str, section: &str, key: &str) -> Option<Vec<String>> {
    let header = format!("[{section}]");
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == header;
            continue;
        }
        if !inside {
            continue;
        }
        if let Some(rest) = line.strip_prefix(&format!("{key} = ")) {
            let names = rest
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .map(|item| item.trim().trim_matches('"').to_string())
                .filter(|item| !item.is_empty())
                .collect();
            return Some(names);
        }
    }
    None
}

fn profile_sections(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter_map(|line| line.strip_prefix("[risk_profiles."))
        .filter_map(|rest| rest.strip_suffix(']'))
        .filter(|name| !name.contains('.'))
        .map(|name| format!("risk_profiles.{name}"))
        .collect()
}

fn renders() -> Vec<String> {
    let bridge = Path::new("/opt/hutch/hutch-daemon");
    vec![
        render_seed("http://127.0.0.1:1/v1").text,
        render_seed_with("http://127.0.0.1:1/v1", Some(bridge)).text,
        rendered(
            &[entry("main", &["mail"]), entry("mail", &[])],
            "http://127.0.0.1:1/v1",
            Some(bridge),
            &[],
        )
        .text,
    ]
}

#[test]
fn the_config_offers_no_built_in_outside_the_named_list() {
    for text in renders() {
        let offered = list_in(&text, "tools", "optional").expect("[tools] optional is rendered");
        for name in &offered {
            assert!(
                OFFERED_BUILTINS.contains(&name.as_str()),
                "{name} is offered but not on Hutch's list:\n{text}"
            );
            assert!(
                !NEVER_OFFERED.contains(&name.as_str()),
                "{name} must never be offered:\n{text}"
            );
        }
    }
}

#[test]
fn ask_user_is_always_offered_and_delegate_only_with_delegates() {
    let alone = render_seed("http://127.0.0.1:1/v1").text;
    assert_eq!(
        list_in(&alone, "tools", "optional"),
        Some(vec!["ask_user".to_string()])
    );
    let with = rendered(
        &[entry("main", &["mail"]), entry("mail", &[])],
        "http://127.0.0.1:1/v1",
        None,
        &[],
    )
    .text;
    assert_eq!(
        list_in(&with, "tools", "optional"),
        Some(vec!["ask_user".to_string(), "delegate".to_string()])
    );
}

#[test]
fn every_risk_profile_names_its_own_approval_lists() {
    for text in renders() {
        let profiles = profile_sections(&text);
        assert!(!profiles.is_empty(), "no risk profile rendered:\n{text}");
        for profile in profiles {
            let auto = list_in(&text, &profile, "auto_approve")
                .unwrap_or_else(|| panic!("{profile} leaves auto_approve to ZeroClaw's default"));
            for name in &auto {
                assert!(
                    LOCAL_READS.contains(&name.as_str()),
                    "{profile} auto-approves {name}, which is not a local read"
                );
            }
            let ask = list_in(&text, &profile, "always_ask")
                .unwrap_or_else(|| panic!("{profile} renders no always_ask"));
            for name in ["web_fetch", "web_search_tool", "browser_open"] {
                assert!(
                    ask.contains(&name.to_string()),
                    "{profile} must always ask for {name}"
                );
            }
        }
    }
}

#[test]
fn nothing_from_zeroclaws_default_list_that_reaches_out_is_auto_approved() {
    for name in ZEROCLAW_DEFAULT_AUTO_APPROVE {
        if LOCAL_READS.contains(name) {
            continue;
        }
        for text in renders() {
            for profile in profile_sections(&text) {
                let auto = list_in(&text, &profile, "auto_approve").unwrap_or_default();
                assert!(
                    !auto.contains(&name.to_string()),
                    "{profile} auto-approves {name}"
                );
            }
        }
    }
}

#[test]
fn local_reads_are_offered_core_tools_only() {
    for name in LOCAL_READS {
        assert!(
            [
                "file_read",
                "glob_search",
                "content_search",
                "memory_recall"
            ]
            .contains(name),
            "{name} is not a ZeroClaw core read tool"
        );
    }
}
