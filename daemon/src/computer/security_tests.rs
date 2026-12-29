//! Security regression tests for bounded input, unmatched secret fields and
//! download path checks.

use std::collections::BTreeMap;
use std::path::Path;

use hutch_policy::ActionClass;

use super::catalog;
use super::classify::{CallContext, call};
use super::classify_parse::{MAX_FILL_TEXT, parse_key};
use super::page::{Element, Page, read_snapshot};
use crate::json::Json;

fn parsed(text: &str) -> Json {
    crate::json::parse(text).expect("json")
}

fn page() -> Page {
    let mut refs = BTreeMap::new();
    for (key, role, name) in [
        ("e1", "textbox", "Name"),
        ("e2", "textbox", "Email"),
        ("e3", "link", "Help"),
    ] {
        refs.insert(
            key.to_string(),
            Element {
                role: role.to_string(),
                name: name.to_string(),
                url: Some("https://shop.example.com/help".to_string()),
                protected: false,
            },
        );
    }
    Page {
        url: Some("https://shop.example.com/cart".to_string()),
        refs,
        fields_checked: true,
        taken_over: false,
    }
}

fn context<'a>(dir: &'a Path) -> CallContext<'a> {
    CallContext {
        workspace: dir,
        app_data: dir,
        bot_id: "alpha",
    }
}

#[test]
fn fill_text_and_press_keys_are_bounded_and_enter_variants_send() {
    let dir = std::env::temp_dir();
    let ctx = context(&dir);
    let long = "a".repeat(MAX_FILL_TEXT + 1);
    let arguments = Json::object(vec![
        ("ref", Json::string("e1")),
        ("text", Json::string(long)),
    ]);
    assert!(call(&page(), catalog::FILL, &arguments, &ctx).is_err());
    let fill = parsed(&format!(
        r#"{{"ref":"e1","text":"{}"}}"#,
        "a".repeat(MAX_FILL_TEXT)
    ));
    assert!(call(&page(), catalog::FILL, &fill, &ctx).is_ok());
    for key in ["Enter", "enter", "Control+ENTER", "NumpadEnter", "Return"] {
        let arguments = Json::object(vec![("key", Json::string(key))]);
        let judged = call(&page(), catalog::PRESS, &arguments, &ctx).expect(key);
        assert_eq!(judged.class, ActionClass::Send, "{key}");
    }
    let tab = parsed(r#"{"key":"Tab"}"#);
    assert_eq!(
        call(&page(), catalog::PRESS, &tab, &ctx)
            .expect("tab")
            .class,
        ActionClass::Network
    );
    let bad = Json::object(vec![("key", Json::string("a\nb"))]);
    assert!(parse_key(&bad).is_err());
    let long_key = Json::object(vec![("key", Json::string("x".repeat(65)))]);
    assert!(parse_key(&long_key).is_err());
}

#[test]
fn press_refuses_text_and_clipboard_chords_and_accepts_navigation_keys() {
    let dir = std::env::temp_dir();
    let ctx = context(&dir);
    for key in [
        "1",
        "a",
        "KeyA",
        "!",
        "Control+v",
        "Control+c",
        "Control+x",
        "Meta+V",
        "Control+Shift+A",
    ] {
        let arguments = Json::object(vec![("key", Json::string(key))]);
        assert!(parse_key(&arguments).is_err(), "{key} was accepted");
        assert!(
            call(&page(), catalog::PRESS, &arguments, &ctx).is_err(),
            "{key} reached the gate"
        );
    }
    for key in [
        "Shift+Tab",
        "Control+Tab",
        "ArrowDown",
        "PageUp",
        "Home",
        "Escape",
        "F5",
        "Control+Enter",
        "Shift+Space",
    ] {
        let arguments = Json::object(vec![("key", Json::string(key))]);
        assert!(parse_key(&arguments).is_ok(), "{key} was refused");
    }
}

#[test]
fn an_unmatched_or_unlabeled_protected_field_blocks_every_fill() {
    let refs =
        parsed(r#"{"e1":{"name":"Name","role":"textbox"},"e2":{"name":"Email","role":"textbox"}}"#);
    let text = "- textbox \"Name\" [ref=e1]\n- textbox \"Email\" [ref=e2]";
    for protected in [vec![String::new()], vec!["Missing".to_string()]] {
        let page = read_snapshot(&refs, text, Some(&protected));
        assert!(page.refs.values().all(|element| element.protected));
        let dir = std::env::temp_dir();
        let ctx = context(&dir);
        let arguments = parsed(r#"{"ref":"e1","text":"x"}"#);
        assert!(call(&page, catalog::FILL, &arguments, &ctx).is_err());
    }
    let matched = read_snapshot(&refs, text, Some(&["Name".to_string()]));
    assert!(matched.refs["e1"].protected);
    assert!(!matched.refs["e2"].protected);
}

#[cfg(unix)]
#[test]
fn download_refuses_a_dangling_symlink_at_its_target() {
    use std::os::unix::fs::symlink;
    let dir = std::env::temp_dir().join(format!(
        "hutch-download-link-{}-{}",
        std::process::id(),
        crate::time::unix_millis()
    ));
    let downloads = dir.join("computer/downloads/alpha");
    std::fs::create_dir_all(&downloads).expect("dirs");
    symlink(dir.join("missing"), downloads.join("help.txt")).expect("symlink");
    let ctx = context(&dir);
    let arguments = parsed(r#"{"ref":"e3","name":"help.txt"}"#);
    let refused = call(&page(), catalog::DOWNLOAD, &arguments, &ctx).expect_err("refused");
    assert!(refused.contains("already exists"), "{refused}");
    let _ = std::fs::remove_dir_all(&dir);
}
